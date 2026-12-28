//! Cuts lines into karaoke tokens and adds readings above (`ruby`) and Latin spelling
//! below (`roman`).

use crate::{
    readings::{en, ja, ko, nan, yue, zh},
    text::{
        ChineseScript, Class, class, convert_chinese, detect_language, is_kana, is_small_kana,
        is_word_joiner, line_language, to_hiragana,
    },
};
use kara_core::{Lang, Line, Token};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MandarinRuby {
    #[default]
    Pinyin,
    Bopomofo,
    None,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct AnnotateOptions<'a> {
    /// `Unknown` = guess from the text.
    pub lang: Lang,
    pub mandarin: MandarinRuby,
    /// Split Latin words into sung syllables (approximate). Off: one token per word, which
    /// also aligns more reliably.
    pub latin_syllables: bool,
    /// Recompute readings even where a line already has them. Off: readings that came with
    /// the lyrics or were edited by hand win over the dictionary.
    pub overwrite: bool,
    /// What was heard on each line ([`crate::verify::Verification::heard`]).
    pub heard: Option<&'a [Option<String>]>,
}

/// Tokens, ruby and romanisation with default options. Safe to call again.
pub fn annotate(lines: &mut [Line], lang: Lang, heard: Option<&[Option<String>]>) {
    annotate_with(lines, &AnnotateOptions { lang, heard, ..Default::default() });
}

pub fn annotate_with(lines: &mut [Line], opt: &AnnotateOptions) {
    let main = if opt.lang == Lang::Unknown {
        let all: Vec<String> = lines.iter().map(text_of).collect();
        detect_language(&all.join("\n")).lang
    } else {
        opt.lang
    };
    for (i, l) in lines.iter_mut().enumerate() {
        let heard = opt.heard.and_then(|h| h.get(i)).and_then(|h| h.as_deref());
        annotate_line(l, main, heard, &[], opt);
    }
}

/// Changes the readings of Japanese words, given as line, first character, length and hiragana. All
/// other readings stay as they are, and so do the times.
pub(crate) fn set_readings(
    lines: &mut [Line],
    lang: Lang,
    readings: &[(usize, usize, usize, String)],
) {
    for (i, l) in lines.iter_mut().enumerate() {
        let own: Vec<_> =
            readings.iter().filter(|r| r.0 == i).map(|r| (r.1, r.2, r.3.clone())).collect();
        if !own.is_empty() {
            annotate_line(l, lang, None, &own, &AnnotateOptions { lang, ..Default::default() });
        }
    }
}

/// Converts Chinese text between Simplified and Traditional, keeping tokens and timing.
/// Japanese and Korean lines are left alone.
pub fn convert_script(lines: &mut [Line], lang: Lang, to: ChineseScript) {
    for l in lines {
        let text = text_of(l);
        if !matches!(line_language(&text, lang), Lang::Zh | Lang::Yue | Lang::Nan) {
            continue;
        }
        let conv: Vec<char> = convert_chinese(&text, to).chars().collect();
        if conv.len() == text.chars().count() {
            let mut at = 0;
            for t in &mut l.tokens {
                let n = t.text.chars().count();
                t.text = conv[at..at + n].iter().collect();
                at += n;
            }
        } else {
            // A phrase changed length (Taiwan vocabulary): convert token by token instead.
            for t in &mut l.tokens {
                t.text = convert_chinese(&t.text, to);
            }
        }
    }
}

fn text_of(l: &Line) -> String {
    l.tokens.iter().map(|t| t.text.as_str()).collect()
}

/// Char ranges of the smallest units to colour: one CJK character (with its small kana),
/// one word in alphabetic scripts. Spaces and punctuation are units of their own, so a
/// closing bracket never rides on a ruby-carrying token or shares its timing.
pub(crate) fn basic_tokens(text: &str) -> Vec<(usize, usize)> {
    let cs: Vec<char> = text.chars().collect();
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        match class(c) {
            Class::Letter | Class::Digit => {
                let mut e = i + 1;
                while e < cs.len() {
                    let k = class(cs[e]);
                    if matches!(k, Class::Letter | Class::Digit) {
                        e += 1;
                    } else if is_word_joiner(cs[e])
                        && e + 1 < cs.len()
                        && class(cs[e + 1]) == Class::Letter
                    {
                        e += 1;
                        // la-la-la is three beats.
                        if cs[e - 1] != '\'' && cs[e - 1] != '’' {
                            break;
                        }
                    } else {
                        break;
                    }
                }
                out.push((i, e));
                i = e;
                continue;
            }
            Class::Han | Class::Kana | Class::Hangul => {
                let small = is_small_kana(c);
                match out.last_mut() {
                    Some(l) if small && l.1 == i && is_kana(cs[i - 1]) => l.1 = i + 1,
                    _ => out.push((i, i + 1)),
                }
            }
            // Opening punctuation, closing punctuation, spaces and symbols each stand alone.
            _ => out.push((i, i + 1)),
        }
        i += 1;
    }
    out
}

struct Piece {
    a: usize,
    b: usize,
    ruby: Option<String>,
    roman: Option<String>,
}

fn annotate_line(
    l: &mut Line,
    main: Lang,
    heard: Option<&str>,
    sung: &[(usize, usize, String)],
    opt: &AnnotateOptions,
) {
    let text = text_of(l);
    let cs: Vec<char> = text.chars().collect();
    if cs.is_empty() {
        return;
    }
    // Char → (start, end, confidence) from the tokens we have.
    let mut times: Vec<(f32, f32, f32)> = Vec::with_capacity(cs.len());
    let mut given: Vec<(usize, usize, String)> = Vec::new();
    for t in &l.tokens {
        let n = t.text.chars().count();
        if n == 0 {
            continue;
        }
        let at = times.len();
        // Punctuation and spaces take no time: they sit at the boundary next to the
        // sung characters instead of stealing duration from them.
        let silent = |c: &char| matches!(class(*c), Class::Space | Class::Punct);
        let own = cs.get(at..at + n).unwrap_or_default();
        let sung: Vec<usize> =
            own.iter().enumerate().filter(|(_, c)| !silent(c)).map(|(k, _)| k).collect();
        let (start, end) = (t.start_ms as f32, t.end_ms as f32);
        let dur = (end - start).max(0.0);
        if sung.is_empty() {
            // A token made only of punctuation or spaces keeps its share of time.
            let d = dur / n as f32;
            for k in 0..n {
                times.push((start + d * k as f32, start + d * (k + 1) as f32, t.confidence));
            }
        } else {
            let d = dur / sung.len() as f32;
            for k in 0..n {
                if let Some(i) = sung.iter().position(|&s| s == k) {
                    let i = i as f32;
                    times.push((start + d * i, start + d * (i + 1.0), t.confidence));
                } else {
                    let before = sung.iter().filter(|&&s| s < k).count() as f32;
                    let b = start + d * before;
                    times.push((b, b, t.confidence));
                }
            }
        }
        if let Some(r) = t.ruby.as_ref().filter(|r| !r.is_empty() && !opt.overwrite) {
            // Ruby covers the sung characters only, never trailing punctuation or spaces.
            let (a, b) =
                (at + sung.first().copied().unwrap_or(0), at + sung.last().map_or(n, |k| k + 1));
            given.push((a, b, r.clone()));
        }
    }
    let lang = line_language(&text, main);
    let pieces = match lang {
        Lang::Ja => {
            given.retain(|g| sung.iter().all(|s| s.0 + s.1 <= g.0 || s.0 >= g.1));
            japanese(&text, &cs, &given, heard, sung)
        }
        Lang::Zh | Lang::Yue | Lang::Nan => {
            let r = match lang {
                Lang::Yue => yue::jyutping(&cs),
                Lang::Nan => nan::tailo(&cs),
                _ => zh::pinyin(&cs),
            };
            plain(&text, |a, b| {
                let r = (a..b).find_map(|i| r[i].clone());
                let edited =
                    given.iter().find(|g| lang != Lang::Zh && g.0 == a).map(|g| g.2.clone());
                let ruby = match (lang, opt.mandarin) {
                    (Lang::Zh, MandarinRuby::None) => None,
                    (Lang::Zh, MandarinRuby::Bopomofo) => r.as_deref().and_then(zh::bopomofo),
                    _ => edited.or(r.clone()),
                };
                (ruby, r)
            })
        }
        Lang::Ko => {
            let r = ko::romanize(&cs);
            plain(&text, |a, b| (None, (a..b).find_map(|i| r[i].clone())))
        }
        _ => plain(&text, |_, _| (None, None)),
    };
    let pieces = if opt.latin_syllables { split_latin(pieces, &cs) } else { pieces };
    let sung = |i: &usize| !matches!(class(cs[*i]), Class::Space | Class::Punct);
    let mut tokens: Vec<Token> = Vec::with_capacity(pieces.len());
    for p in pieces {
        let f = (p.a..p.b).find(sung).unwrap_or(p.a);
        let e = (p.a..p.b).rev().find(sung).unwrap_or(p.b - 1);
        tokens.push(Token {
            text: cs[p.a..p.b].iter().collect(),
            start_ms: times[f].0.max(0.0).round() as u32,
            end_ms: times[e].1.max(times[f].0).round() as u32,
            ruby: p.ruby,
            roman: p.roman,
            confidence: times[p.a..p.b].iter().map(|t| t.2).sum::<f32>() / (p.b - p.a) as f32,
        });
    }
    l.tokens = tokens;
}

fn plain(text: &str, f: impl Fn(usize, usize) -> (Option<String>, Option<String>)) -> Vec<Piece> {
    basic_tokens(text)
        .into_iter()
        .map(|(a, b)| {
            let (ruby, roman) = f(a, b);
            Piece { a, b, ruby, roman }
        })
        .collect()
}

fn japanese(
    text: &str,
    cs: &[char],
    given: &[(usize, usize, String)],
    heard: Option<&str>,
    sung: &[(usize, usize, String)],
) -> Vec<Piece> {
    let mut words = ja::analyze(text);
    if let Some(h) = heard {
        ja::apply_heard(&mut words, h);
    }
    for (start, len, reading) in sung {
        ja::read_as(&mut words, *start, *len, reading);
    }
    // Kana sung on each span of characters.
    let mut spans: Vec<(usize, usize, Option<String>)> = Vec::new();
    for w in &words {
        if w.particle {
            let r = w.reading.replace('は', "わ").replace('へ', "え");
            for (k, c) in r.chars().enumerate().take(w.len) {
                spans.push((w.start + k, w.start + k + 1, Some(c.to_string())));
            }
            continue;
        }
        let mut at = w.start;
        let said: Vec<char> = w.surface.chars().collect();
        for (n, r) in ja::furigana(&w.surface, &w.reading) {
            // 舞ひ is written so and sung まい.
            let r = r.or_else(|| {
                said.get(at - w.start).filter(|c| n == 1 && **c != cs[at]).map(|c| c.to_string())
            });
            spans.push((at, at + n, r));
            at += n;
        }
    }
    for g in given {
        // Readings from before historical spelling was understood: 舞(まい)ひ.
        if words.iter().any(|w| w.start <= g.0 && w.start + w.len > g.1 && w.reading == g.2) {
            continue;
        }
        spans.retain(|s| s.1 <= g.0 || s.0 >= g.1);
        spans.push((g.0, g.1, Some(g.2.clone())));
    }
    spans.sort_by_key(|s| s.0);
    // Merge the basic tokens covered by a multi-character reading (今日). Punctuation
    // and spaces stay separate and never ride on a ruby span.
    let mut tokens: Vec<(usize, usize)> = Vec::new();
    for t in basic_tokens(text) {
        let is_sung = |r: (usize, usize)| {
            (r.0..r.1).all(|i| !matches!(class(cs[i]), Class::Punct | Class::Space))
        };
        let glued = is_sung(t)
            && tokens.last().is_some_and(|l: &(usize, usize)| {
                is_sung(*l)
                    && spans.iter().any(|s| s.2.is_some() && s.0 < l.1 && s.0 >= l.0 && s.1 > t.0)
            });
        match tokens.last_mut() {
            Some(l) if glued => l.1 = t.1,
            _ => tokens.push(t),
        }
    }
    let kana: Vec<(bool, String)> = tokens
        .iter()
        .map(|&(a, b)| {
            let mut s = String::new();
            let mut ruby = false;
            let mut i = a;
            while i < b {
                match spans.iter().find(|x| x.0 == i) {
                    Some((_, e, Some(r))) => {
                        s.push_str(r);
                        ruby |= (i..*e).any(|k| crate::text::is_han(cs[k]));
                        i = *e;
                    }
                    _ => {
                        if is_kana(cs[i]) {
                            s.push_str(&to_hiragana(&cs[i].to_string()));
                        }
                        i += 1;
                    }
                }
            }
            (ruby, s)
        })
        .collect();
    let parts: Vec<&str> = kana.iter().map(|k| k.1.as_str()).collect();
    let roman = ja::romaji(&parts);
    tokens
        .iter()
        .zip(&kana)
        .zip(roman)
        .map(|((&(a, b), (ruby, k)), r)| {
            // Ruby is only ever attached to a token that actually contains kanji.
            let ruby = (*ruby && !k.is_empty() && (a..b).any(|i| crate::text::is_han(cs[i])))
                .then(|| k.clone());
            Piece { a, b, ruby, roman: (!r.is_empty()).then_some(r) }
        })
        .collect()
}

fn split_latin(pieces: Vec<Piece>, cs: &[char]) -> Vec<Piece> {
    let mut out = Vec::with_capacity(pieces.len());
    for p in pieces {
        let letters = |i: usize| class(cs[i]) == Class::Letter;
        let (Some(f), Some(l)) =
            ((p.a..p.b).find(|&i| letters(i)), (p.a..p.b).rev().find(|&i| letters(i)))
        else {
            out.push(p);
            continue;
        };
        let parts = en::syllables(&cs[f..=l]);
        if parts.len() < 2 {
            out.push(p);
            continue;
        }
        let (mut a, mut at) = (p.a, f);
        for (k, n) in parts.iter().enumerate() {
            at += n;
            let b = if k + 1 == parts.len() { p.b } else { at };
            out.push(Piece { a, b, ruby: None, roman: None });
            a = b;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{RawLine, RawLyrics};

    fn line(text: &str) -> Vec<Line> {
        RawLyrics { lines: vec![RawLine::timed(text, 1000, Some(3000))], ..Default::default() }
            .to_lines()
    }
    fn show(l: &Line) -> String {
        l.tokens
            .iter()
            .map(|t| {
                format!(
                    "{}{}",
                    t.text,
                    t.ruby.as_ref().map(|r| format!("[{r}]")).unwrap_or_default()
                )
            })
            .collect::<Vec<_>>()
            .join("|")
    }
    fn roman(l: &Line) -> String {
        l.tokens.iter().filter_map(|t| t.roman.as_deref()).collect::<Vec<_>>().join(" ")
    }
    #[test]
    fn japanese_tokens() {
        let mut l = line("今日は未来を歌うキャンディ、oh yes");
        annotate(&mut l, Lang::Ja, None);
        assert_eq!(
            show(&l[0]),
            "今日[きょう]|は|未[み]|来[らい]|を|歌[うた]|う|キャ|ン|ディ|、|oh| |yes"
        );
        assert_eq!(roman(&l[0]), "kyou wa mi rai o uta u kya n di");
        let again = l.clone();
        annotate(&mut l, Lang::Ja, None);
        assert_eq!(l, again);
        assert!(l[0].tokens.windows(2).all(|w| w[0].end_ms <= w[1].start_ms + 1));
        assert_eq!((l[0].tokens[0].start_ms, l[0].tokens.last().unwrap().end_ms), (1000, 3000));
    }
    #[test]
    fn closing_punctuation_is_standalone() {
        // 魔王魂「シャイニングスター」 (作詞・作曲: 森田交一), free download:
        // https://maou.audio/14_shining_star
        let text = "「シャイニングスター」綴れば";
        let mut l = line(text);
        annotate(&mut l, Lang::Ja, None);
        assert_eq!(text_of(&l[0]), text);
        let brackets: Vec<_> =
            l[0].tokens.iter().filter(|t| matches!(t.text.as_str(), "「" | "」")).collect();
        assert_eq!(brackets.len(), 2);
        for t in brackets {
            assert!(t.ruby.is_none());
            assert!(t.roman.is_none());
        }
        assert!(l[0].tokens.iter().any(|t| t.text == "綴" && t.ruby.as_deref() == Some("つづ")));
    }
    #[test]
    fn heard_reading() {
        let mut l = line("この運命を信じて");
        annotate(&mut l, Lang::Ja, Some(&[Some("このさだめを信じて".into())]));
        assert_eq!(show(&l[0]), "こ|の|運命[さだめ]|を|信[しん]|じ|て");
    }
    #[test]
    fn chinese() {
        let mut l = line("「快樂」的音樂, baby");
        annotate(&mut l, Lang::Zh, None);
        assert_eq!(show(&l[0]), "「|快[kuài]|樂[lè]|」|的[de]|音[yīn]|樂[yuè]|,| |baby");
        annotate_with(
            &mut l,
            &AnnotateOptions {
                lang: Lang::Zh,
                mandarin: MandarinRuby::Bopomofo,
                ..Default::default()
            },
        );
        assert_eq!(
            l[0].tokens.iter().find(|t| t.text == "快").and_then(|t| t.ruby.as_deref()),
            Some("ㄎㄨㄞˋ")
        );
        annotate(&mut l, Lang::Yue, None);
        assert_eq!(
            l[0].tokens.iter().filter(|t| t.text == "樂").nth(1).and_then(|t| t.roman.as_deref()),
            Some("ngok6")
        );
        convert_script(&mut l, Lang::Zh, ChineseScript::Simplified);
        assert_eq!(text_of(&l[0]), "「快乐」的音乐, baby");
    }
    #[test]
    fn korean_and_english() {
        let mut l = line("같이 걸어");
        annotate(&mut l, Lang::Ko, None);
        assert_eq!(roman(&l[0]), "ga chi geo reo");
        let mut l = line("Remember la-la, don't go");
        annotate(&mut l, Lang::En, None);
        assert_eq!(show(&l[0]), "Remember| |la-|la|,| |don't| |go");
        annotate_with(
            &mut l,
            &AnnotateOptions { lang: Lang::En, latin_syllables: true, ..Default::default() },
        );
        assert_eq!(
            l[0].tokens[..3].iter().map(|t| t.text.as_str()).collect::<Vec<_>>(),
            ["Re", "mem", "ber"]
        );
    }
    #[test]
    fn odd_input() {
        for s in ["", "…", "「", "♪ la", "(", "ー", "ゃ", "''"] {
            let mut l = line(s);
            annotate(&mut l, Lang::Ja, Some(&[Some(String::new())]));
            annotate(&mut l, Lang::Unknown, None);
            assert_eq!(text_of(&l[0]), s);
        }
    }
}
