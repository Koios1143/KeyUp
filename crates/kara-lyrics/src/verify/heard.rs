//! Cleaning what the speech model wrote, and building lines from it alone.

use super::units::timeline;
use crate::{
    annotate::basic_tokens,
    text::{Class, class, fold, is_opening, unit_count},
    types::{HeardSegment, HeardToken},
};
use kara_core::{Lang, Line, LyricOrigin, Part, Token};
use regex::Regex;
use std::{collections::BTreeMap, sync::LazyLock};

/// Sentences speech models make up over music or silence. Matched on folded text.
static PHANTOM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)
        字幕(由|组|提供|志愿者|制作|by)|中文字幕|请不吝点赞|点赞.{0,4}订阅|订阅.{0,6}(频道|转发|打赏)|明镜(与点点|火拍)|amara\ ?org|感谢(您的)?(收看|观看|聆听)|谢谢(大家)?(收看|观看|聆听)|下(期|集)再见|
        ^(词|曲|作词|作曲|编曲|演唱)\ .{1,20}$|
        ご(视|視)聴(いただき)?ありがとう|ちゃんねる登录|ちゃんねる登録|次回(の)?(动|動)画|字幕视聴|
        시청해.{0,4}감사|구독.{0,6}좋아요|(mbc|kbs|sbs)\ ?뉴스|자막\ ?(제공|by)|한글자막|다음\ 영상|
        thank(s|\ you)\ for\ (watching|listening)|subscribe\ to\ (my|our|the)|like\ and\ subscribe|subtitles?\ by|captions?\ by|transcri(bed|ption)\ by|translated\ by|see\ you\ (in\ the\ )?next\ (time|video)|copyright\ .{0,20}all\ rights
        ",
    )
    .expect("phantom phrases")
});

/// Drops invented sentences, impossible speech rates and endless loops. Loops are cut to
/// two rounds rather than removed, because songs do repeat.
pub fn filter_heard(heard: &[HeardSegment]) -> Vec<HeardSegment> {
    let mut out: Vec<HeardSegment> = Vec::with_capacity(heard.len());
    for s in heard {
        let f = fold(&s.text);
        if f.chars().all(|c| !c.is_alphanumeric()) || PHANTOM.is_match(&f) {
            continue;
        }
        if !s.tokens.is_empty()
            && s.tokens.iter().map(|t| t.confidence).sum::<f32>() / (s.tokens.len() as f32) < 0.12
        {
            continue;
        }
        let mut s = s.clone();
        cut_loop(&mut s);
        // More than 18 units per second is not singing.
        let secs = s.end_ms.saturating_sub(s.start_ms) as f32 / 1000.0;
        let n = unit_count(&s.text);
        if n >= 8 && secs > 0.0 && n as f32 / secs > 18.0 {
            continue;
        }
        // The same sentence over and over with no change is a decoder stuck on noise.
        let same = out.iter().rev().take_while(|p| p.text == s.text).count();
        if same >= 5 {
            continue;
        }
        out.push(s);
    }
    out
}

fn cut_loop(s: &mut HeardSegment) {
    let chars: Vec<char> = s.text.chars().collect();
    let n = chars.len();
    for p in 1..=24.min(n / 6) {
        let mut i = 0;
        while i + p * 6 <= n {
            let mut k = i + p;
            while k < n && chars[k] == chars[k - p] {
                k += 1;
            }
            let rounds = (k - i) / p;
            let secs = {
                let (_, t) = timeline(s);
                (t[k - 1].1.saturating_sub(t[i].0)) as f32 / 1000.0
            };
            if rounds >= 12 || (rounds >= 6 && (rounds * p) as f32 / secs.max(0.1) > 9.0) {
                let (text, times) = timeline(s);
                let keep: Vec<usize> = (0..n).filter(|&x| x < i + p * 2 || x >= k).collect();
                let tc: Vec<char> = text.chars().collect();
                s.tokens = keep
                    .iter()
                    .filter(|&&x| !tc[x].is_whitespace())
                    .map(|&x| HeardToken {
                        text: tc[x].to_string(),
                        start_ms: times[x].0,
                        end_ms: times[x].1,
                        confidence: times[x].2,
                    })
                    .collect();
                s.text = keep.iter().map(|&x| tc[x]).collect();
                return;
            }
            i += 1;
        }
    }
}

/// A char of recognised text with its time.
#[derive(Clone, Copy)]
struct Ch {
    c: char,
    start: u32,
    end: u32,
    conf: f32,
}

/// Lines from recognition alone, for songs without usable lyrics. Breaks at pauses and
/// punctuation, keeps lines short enough to read on a TV, drops punctuation at the ends.
pub fn from_heard(heard: &[HeardSegment], lang: Lang) -> Vec<Line> {
    let heard = filter_heard(heard);
    let mut out: Vec<Line> = Vec::new();
    for s in &heard {
        let (text, times) = timeline(s);
        let chars: Vec<Ch> = text
            .chars()
            .zip(times)
            .map(|(c, t)| Ch { c, start: t.0, end: t.1, conf: t.2 })
            .collect();
        let tokens = basic_tokens(&text);
        // Token gaps, in order.
        let mut pieces = vec![(0usize, tokens.len())];
        while let Some(at) = pieces.iter().position(|&(a, b)| too_long(&chars, &tokens[a..b])) {
            let (a, b) = pieces[at];
            let Some(cut) = best_cut(&chars, &tokens, a, b) else { break };
            pieces.splice(at..=at, [(a, cut), (cut, b)]);
        }
        for (a, b) in pieces {
            let line = make_line(&chars, &tokens[a..b], out.len(), s.lang, lang);
            out.extend(line);
        }
    }
    // Leftover scraps join the line before them.
    let mut i = 1;
    while i < out.len() {
        let text: String = out[i].tokens.iter().map(|t| t.text.as_str()).collect();
        let prev: String = out[i - 1].tokens.iter().map(|t| t.text.as_str()).collect();
        if unit_count(&text) <= 2
            && out[i].start_ms.saturating_sub(out[i - 1].end_ms) < 400
            && unit_count(&prev) + unit_count(&text) <= limit(&prev)
        {
            let l = out.remove(i);
            let p = &mut out[i - 1];
            if let Some(t) = p.tokens.last_mut()
                && t.text.chars().last().is_some_and(|c| class(c) == Class::Letter)
            {
                t.text.push(' ');
            }
            p.end_ms = l.end_ms;
            p.tokens.extend(l.tokens);
        } else {
            i += 1;
        }
    }
    for (i, l) in out.iter_mut().enumerate() {
        l.id = format!("h{i}");
    }
    out
}

fn limit(text: &str) -> usize {
    if text.chars().any(|c| matches!(class(c), Class::Kana)) {
        18
    } else if text.chars().any(|c| matches!(class(c), Class::Han | Class::Hangul)) {
        14
    } else {
        9
    }
}

fn too_long(chars: &[Ch], t: &[(usize, usize)]) -> bool {
    let (Some(f), Some(l)) = (t.first(), t.last()) else { return false };
    if t.len() < 2 {
        return false;
    }
    let text: String = chars[f.0..l.1].iter().map(|c| c.c).collect();
    let pause = t.windows(2).any(|w| gap(chars, w[0], w[1]) > 700);
    let sentence = t[..t.len() - 1].iter().any(|x| ends_clause(chars, *x) == 2);
    unit_count(&text) > limit(&text)
        || chars[l.1 - 1].end.saturating_sub(chars[f.0].start) > 9000
        || pause
        || sentence
}

fn gap(chars: &[Ch], a: (usize, usize), b: (usize, usize)) -> u32 {
    let end =
        chars[a.0..a.1].iter().filter(|c| !c.c.is_whitespace()).map(|c| c.end).max().unwrap_or(0);
    chars[b.0].start.saturating_sub(end)
}

/// 2 = sentence end, 1 = comma or space between CJK words, 0 = nothing.
fn ends_clause(chars: &[Ch], t: (usize, usize)) -> u8 {
    let mut level = 0;
    for (i, c) in chars[t.0..t.1].iter().enumerate() {
        level = level.max(match c.c {
            '。' | '！' | '？' | '!' | '?' | ';' | '；' | '\n' => 2,
            '.' if i > 0 && chars[t.0 + i - 1].c != '.' => 2,
            '，' | ',' | '、' | '…' | '：' | ':' => 1,
            ' ' | '　'
                if i > 0 && matches!(class(chars[t.0 + i - 1].c), Class::Han | Class::Kana) =>
            {
                1
            }
            _ => 0,
        });
    }
    level
}

fn best_cut(chars: &[Ch], tokens: &[(usize, usize)], a: usize, b: usize) -> Option<usize> {
    let units = |x: usize, y: usize| (y - x) as f32;
    (a + 1..b)
        .map(|k| {
            let g = gap(chars, tokens[k - 1], tokens[k]) as f32;
            let clause = f32::from(ends_clause(chars, tokens[k - 1]));
            let (l, r) = (units(a, k), units(k, b));
            let balance = (l.min(r) / l.max(r)).clamp(0.0, 1.0);
            // Function words start a phrase in English, end one in Japanese.
            let word: String = chars[tokens[k].0..tokens[k].1].iter().map(|c| c.c).collect();
            let opener = matches!(
                word.trim().to_lowercase().as_str(),
                "and"
                    | "but"
                    | "when"
                    | "if"
                    | "that"
                    | "to"
                    | "in"
                    | "on"
                    | "with"
                    | "for"
                    | "so"
                    | "like"
                    | "just"
                    | "i"
                    | "you"
                    | "we"
                    | "'cause"
                    | "because"
                    | "till"
                    | "until"
            );
            (
                g.min(3000.0) / 700.0 * 2.0
                    + clause * 1.6
                    + balance * 1.2
                    + if opener { 0.6 } else { 0.0 }
                    - if l < 3.0 || r < 3.0 { 1.5 } else { 0.0 },
                k,
            )
        })
        .max_by(|x, y| x.0.total_cmp(&y.0))
        .map(|x| x.1)
}

fn make_line(
    chars: &[Ch],
    tokens: &[(usize, usize)],
    n: usize,
    seg: Lang,
    lang: Lang,
) -> Option<Line> {
    let mut out: Vec<Token> = Vec::new();
    for &(a, b) in tokens {
        let cs = &chars[a..b];
        // Speech models punctuate; karaoke lines do not.
        let text: String = cs
            .iter()
            .map(|c| c.c)
            .filter(|&c| {
                !matches!(
                    c,
                    '，' | '。'
                        | '、'
                        | '！'
                        | '？'
                        | '；'
                        | '：'
                        | '…'
                        | ','
                        | '.'
                        | '!'
                        | '?'
                        | ';'
                        | ':'
                        | '"'
                        | '「'
                        | '」'
                ) && !is_opening(c)
            })
            .collect();
        if text.trim().is_empty() {
            continue;
        }
        let sung: Vec<&Ch> =
            cs.iter().filter(|c| !matches!(class(c.c), Class::Space | Class::Punct)).collect();
        let (Some(f), Some(l)) = (sung.first(), sung.last()) else { continue };
        out.push(Token {
            text,
            start_ms: f.start,
            end_ms: l.end.max(f.start),
            ruby: None,
            roman: None,
            confidence: sung.iter().map(|c| c.conf).sum::<f32>() / sung.len() as f32,
        });
    }
    if let Some(t) = out.last_mut() {
        t.text = t.text.trim_end().to_string();
    }
    let (f, l) = (out.first()?, out.last()?);
    let _ = (seg, lang);
    Some(Line {
        id: format!("h{n}"),
        start_ms: f.start_ms,
        end_ms: l.end_ms,
        part: Part::A,
        background: false,
        spoken: None,
        confidence: out.iter().map(|t| t.confidence).sum::<f32>() / out.len() as f32,
        tokens: out,
        translations: BTreeMap::new(),
        origin: LyricOrigin::Model,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn seg(text: &str, start: u32, per: u32) -> HeardSegment {
        let mut t = start;
        let tokens: Vec<HeardToken> = text
            .chars()
            .filter(|c| c.is_alphanumeric())
            .map(|c| {
                t += per;
                HeardToken { text: c.to_string(), start_ms: t - per, end_ms: t, confidence: 0.9 }
            })
            .collect();
        HeardSegment { start_ms: start, end_ms: t, text: text.into(), tokens, lang: Lang::Zh }
    }
    fn text(l: &Line) -> String {
        l.tokens.iter().map(|t| t.text.as_str()).collect()
    }
    #[test]
    fn phantoms_and_loops() {
        let h = [
            seg("請不吝點贊訂閱轉發打賞支持", 0, 200),
            seg("走過山路", 5000, 300),
            seg("Thank you for watching!", 9000, 100),
            seg(&"啦".repeat(60), 12_000, 50),
        ];
        let f = filter_heard(&h);
        assert_eq!(f.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["走過山路", "啦啦"]);
    }
    #[test]
    fn breaks_lines() {
        let l = from_heard(
            &[seg("今天的雨下得很慢，我在車站等你回來。燈一盞一盞地亮了", 1000, 250)],
            Lang::Zh,
        );
        assert_eq!(
            l.iter().map(text).collect::<Vec<_>>(),
            ["今天的雨下得很慢", "我在車站等你回來", "燈一盞一盞地亮了"]
        );
        assert!(l.windows(2).all(|w| w[0].end_ms <= w[1].start_ms));
        assert_eq!(l[0].origin, LyricOrigin::Model);
    }
}
