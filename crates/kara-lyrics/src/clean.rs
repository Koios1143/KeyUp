//! Separates what is sung from what is not: credits, section markers, adverts, remarks.
//! Nothing is thrown away; everything removed goes to `metadata` or `sections`.

use crate::{
    formats::limits::MAX_LINES,
    readings::ja,
    text::{ChineseScript, Class, class, convert_chinese, fold, is_han, is_kana, to_hiragana},
    types::{RawLine, RawLyrics, RawSection, RubySpan, SyncLevel},
};
use kara_core::SectionKind;
use regex::Regex;
use std::sync::LazyLock;

macro_rules! re {
    ($name:ident, $re:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).expect(stringify!($name)));
    };
}

// Compared after folding to simplified Chinese and lower case.
re!(
    ROLE,
    r"(?x)
    作词|作曲|填词|谱曲|编曲|词曲|制作|监制|混音|录音|母带|和声|和音|配唱|吉他|贝斯|鼓手|键盘|钢琴|弦乐|小提琴|大提琴|二胡|古筝|笛子|
    出品|发行|策划|统筹|企划|营销|推广|宣发|封面|曲绘|海报|调教|调音|后期|演唱|原唱|翻唱|歌手|专辑|歌名|歌曲名|版权|著作权|工作室|经纪|
    歌词编辑|歌词制作|时间轴|字幕|翻译|音译|校对|标准收录|乐团|乐队|指挥|编程|总监|导演|视频|文案|题字|美工|剪辑|
    原作|编词|作词作曲|歌词|主唱|伴奏|协力|
    ^(词|曲|编|唱|歌|唄|op|sp|isrc|upc|cv|pv|mv)$|
    \b(lyrics?|lyricists?|compos(er|ed|ition)s?|arrang(er|ed|ement)s?|produc(er|ed|tion)s?|mix(ing|ed|er)?|master(ing|ed)?|engineers?|record(ing|ed)|
    vocals?|chorus|guitars?|bass|drums?|keyboards?|piano|strings|violin|cello|synth(esizer)?|programming|writers?|songwriters?|written|music|words|
    publish(er|ed|ing)|copyright|director|label|artists?|album|title|studio|translat(ed|or|ion)|illustrat(or|ion)|movie|tuning)\b|
    ミックス|マスタリング|イラスト|ボーカル|ギター|ベース|ドラム|動画|动画|绘|调声|
    작사|작곡|편곡|프로듀서|보컬|믹싱|마스터링|녹음|기타"
);
re!(KEY_VALUE, r"^\s*(?:[\[【(（]\s*)?([^:：]{1,48}?)\s*[:：]\s*(.*)$");
re!(
    BY,
    r"(?i)^\s*(lyrics?|music|words|written|composed|arranged|produced|mixed|mastered|recorded|performed|translated|subtitles?|lrc|vocals?|song)(\s*(?:and|&|/|,)\s*\w+)*\s+by\b[\s:：]*(.+)$"
);
re!(
    HEAD_CREDIT,
    r"^\s*(作词|作曲|编曲|词曲|填词|演唱|原唱|制作人|作词作曲|작사|작곡|편곡)\s*[ 　/／]\s*\S.{0,40}$"
);
re!(
    REMARK,
    r"(?ix)
    tme享有|未经.{0,12}(许可|授权|同意)|不得翻唱|版权所有|歌词贡献者|翻译贡献者|以下歌词|关注.{0,8}公众号|更多歌词|暂无歌词|
    歌词为.{0,4}翻译|本歌词|qq群|https?://|www\.|\.com\b|rentanadviser|^\W*you\ might\ also\ like\W*$|\d+embed$|get\ tickets\ as|
    (中文)?歌词翻译|字幕(组|志愿者|由)|^\s*\d+\ contributors?"
);
// Songs say these as well, so they count only before the first line and at the very end.
re!(
    EDGE_REMARK,
    r"(?ix)著作权|歌词来自|歌词由|微信|扫码|点赞|订阅|see\ .{2,40}\ live|get\ tickets|you\ might\ also\ like|^\W*embed\W*$|^\W*(the\ )?(end|fin|完)\W*$"
);
// "他對著鋼琴說：別走" is a line, not the name of a pianist.
re!(
    SPEECH,
    r"(?i)(说|道|问|喊|讲|想|答|叫|唱着|听见|听到)$|\b(said|says?|told|tells?|asked|asks?|sang|sings?|whispers?|whispered)\b|\b(i|you|he|she|we|they)\b|[我你他她]"
);
re!(
    INSTRUMENTAL,
    r"(?i)纯音乐.{0,3}(请欣赏)?|没有填词|^\W*(instrumental|off\s*vocal|歌なし|インスト(ゥルメンタル)?)\W*$|此歌曲为.{0,4}无歌词"
);
re!(
    SECTION,
    r"(?ix)^\s*
    (?P<open>[\[【(（〔<＜*]\s*)?
    (?P<label>
      intro|verse|pre[\s-]?chorus|post[\s-]?chorus|chorus|hook|bridge|refrain|interlude|outro|coda|(?:guitar|piano|sax|drum)?\s*solo|instrumental(?:\s+break)?|break(?:down)?|drop|rap|
      前奏|间奏|尾奏|主歌|副歌|导歌|桥段|独奏|念白|イントロ|アウトロ|间奏|サビ|大サビ|落ちサビ|[a-dＡ-Ｄ]メロ|セリフ|台词|
      인트로|아웃트로|후렴|간주|벌스|코러스|브릿지|랩
    )
    \s*(?P<num>\d{1,2}|[a-c]|[一二三四]|[ivx]{1,3})?\s*
    (?:[x×]\s*\d)?\s*
    (?P<who>[:：]\s*(?P<name>[^\])）】]{1,60}))?
    (?P<colon>[:：])?\s*
    (?P<close>[\]】)）〕>＞*])?\s*$"
);
re!(
    REPEAT,
    r"(?i)^\W*(repeat(\s+(from|to))?(\s*(\*|※|#|\w+(\s+\d)?))?|(※|\*|#|△|☆)?\s*(くり返し|繰り返し|重复|反复|반복)(\s*\S{1,8})?)\W*$"
);
re!(TIMES, r"(?i)[\s　]*[\(（\[]?\s*(?:repeat\s*)?[x×＊*]\s*([2-8])\s*[\)）\]]?\s*$");
re!(DECOR, r"^[\s♪♫♬～~*＊※☆★\-—–=_.…·•、。,|/\\#△▲◆◇○●]*$");

fn section_kind(label: &str) -> SectionKind {
    let l = label.to_lowercase();
    let has = |xs: &[&str]| xs.iter().any(|x| l.contains(x));
    if has(&["solo", "独奏", "instrumental", "interlude", "间奏", "간주", "break", "drop"]) {
        SectionKind::Solo
    } else if has(&["pre", "导歌", "bメロ", "ｂメロ"]) {
        SectionKind::PreChorus
    } else if has(&["chorus", "hook", "refrain", "副歌", "サビ", "후렴", "코러스"]) {
        SectionKind::Chorus
    } else if has(&["bridge", "桥段", "cメロ", "ｃメロ", "브릿지"]) {
        SectionKind::Bridge
    } else if has(&["intro", "前奏", "イントロ", "인트로"]) {
        SectionKind::Intro
    } else if has(&["outro", "coda", "尾奏", "アウトロ", "아웃트로"]) {
        SectionKind::Outro
    } else if has(&["verse", "主歌", "aメロ", "ａメロ", "벌스"]) {
        SectionKind::Verse
    } else {
        SectionKind::Other
    }
}

/// `(key, value)` when the line is a credit such as `作詞：某人`.
pub fn credit(line: &str) -> Option<(String, String)> {
    let norm = convert_chinese(line, ChineseScript::Simplified).to_lowercase();
    if let Some(c) = KEY_VALUE.captures(&norm)
        && ROLE.is_match(c[1].trim())
        && !SPEECH.is_match(c[1].trim())
        && unit_len(&c[1]) <= 8
        // "music: it saves me tonight" – a sentence, not a name list
        && (c[2].chars().any(is_han) || c[2].split_whitespace().count() <= 12)
    {
        let o = KEY_VALUE.captures(line)?;
        return Some((
            o[1].trim().to_string(),
            o[2].trim().trim_end_matches([')', '）', '】', ']']).to_string(),
        ));
    }
    BY.captures(line).map(|c| (c[1].to_string(), c[3].trim().to_string()))
}

fn unit_len(s: &str) -> usize {
    crate::text::unit_count(s)
}

/// Tidies lyrics in place. Idempotent.
pub fn clean(raw: &mut RawLyrics) {
    // An empty timestamped line marks where the previous one stops.
    for i in 1..raw.lines.len() {
        if DECOR.is_match(&raw.lines[i].text)
            && let Some(t) = raw.lines[i].start_ms
        {
            let p = &mut raw.lines[i - 1];
            if p.end_ms.is_none_or(|e| e > t)
                && p.start_ms.is_some_and(|s| s < t)
                && p.words.is_empty()
            {
                p.end_ms = Some(t);
            }
        }
    }
    let total = raw.lines.len();
    let (title, artist) = (
        raw.title.as_deref().map(names).unwrap_or_default(),
        raw.artist.as_deref().map(fold).unwrap_or_default(),
    );
    let mut out: Vec<RawLine> = Vec::with_capacity(total);
    let mut section_singer: Option<String> = None;
    let old_sections = std::mem::take(&mut raw.sections);
    let mut moved: Vec<Option<usize>> = Vec::with_capacity(total + 1);
    let mut sung_yet = false;
    for (idx, mut line) in std::mem::take(&mut raw.lines).into_iter().enumerate() {
        moved.push(Some(out.len()));
        line.trim();
        let text = line.text.clone();
        if DECOR.is_match(&text) {
            continue;
        }
        // NetEase's rows of names, which arrive as plain text when a song has nothing else.
        if text.starts_with("{\"") && crate::formats::yrc::json_credit(raw, &text) {
            continue;
        }
        let simp = convert_chinese(&text, ChineseScript::Simplified);
        if INSTRUMENTAL.is_match(&simp) && total <= 12 {
            raw.instrumental = true;
            raw.meta("remark", text);
            continue;
        }
        if let Some(c) = SECTION.captures(&simp) {
            let bracket = c.name("open").is_some() && c.name("close").is_some();
            let label = c.name("label").map_or("", |m| m.as_str());
            let plain_ok = c.name("num").is_some()
                || c.name("colon").is_some()
                || c.name("who").is_some()
                || !matches!(
                    label.to_lowercase().as_str(),
                    "hook"
                        | "bridge"
                        | "break"
                        | "drop"
                        | "solo"
                        | "rap"
                        | "breakdown"
                        | "coda"
                        | "台词"
                        | "랩"
                );
            if bracket || (plain_ok && c.name("open").is_none()) {
                raw.sections.push(RawSection {
                    kind: section_kind(label),
                    label: text
                        .trim_matches(|c: char| "[]【】()（）〔〕<>＜＞*".contains(c))
                        .trim()
                        .to_string(),
                    line: out.len(),
                });
                section_singer = c.name("name").map(|m| m.as_str().trim().to_string());
                continue;
            }
        }
        if REPEAT.is_match(&simp) {
            raw.meta("repeat", text);
            continue;
        }
        if let Some((k, v)) = credit(&text) {
            raw.meta(format!("credit:{k}"), v);
            continue;
        }
        let head = !sung_yet && idx < 12;
        if head && HEAD_CREDIT.is_match(&simp) {
            raw.meta("credit", text);
            continue;
        }
        if REMARK.is_match(&simp)
            || (!sung_yet && idx < 12 || idx + 4 >= total) && EDGE_REMARK.is_match(&simp)
        {
            raw.meta("remark", text);
            continue;
        }
        if head && !title.is_empty() {
            let f = joined(&text);
            // Songs may well begin with their name; [`crate::verify`] listens for it.
            let is_title =
                title.contains(&f) && raw.sync != SyncLevel::None && line.start_ms == Some(0);
            if is_title
                || (title.iter().any(|t| f.contains(t.as_str()))
                    && !artist.is_empty()
                    && artist
                        .split([' ', '/', '&'])
                        .any(|a| a.chars().count() > 1 && f.contains(a))
                    && text.contains(['-', '–', '—', '/']))
            {
                raw.meta("heading", text);
                continue;
            }
        }
        sung_yet = true;
        if line.singer.is_none() {
            line.singer.clone_from(&section_singer);
        }
        extract_rubies(&mut line);
        line.trim();
        widen_rubies(&mut line);
        // "la la la (x3)"
        let mut copies = 1;
        if let Some(c) = TIMES.captures(&line.text)
            && c.get(0).is_some_and(|m| m.start() > 0)
        {
            copies = if line.start_ms.is_none() { c[1].parse().unwrap_or(1) } else { 1 };
            let keep = line.text[..c.get(0).map_or(0, |m| m.start())].chars().count();
            let n = line.text.chars().count();
            line.remove(keep, n);
        }
        if line.text.trim().is_empty() {
            continue;
        }
        for _ in 0..copies {
            if out.len() < MAX_LINES {
                out.push(line.clone());
            }
        }
    }
    moved.push(Some(out.len()));
    raw.sections.extend(old_sections.into_iter().map(|s| RawSection {
        line: moved.get(s.line).copied().flatten().unwrap_or(out.len()),
        ..s
    }));
    raw.sections.sort_by_key(|s| s.line);
    raw.lines = out;
}

fn joined(s: &str) -> String {
    fold(s).split_whitespace().collect()
}
/// What a heading may call the song: databases add remarks to a title that the lyrics leave out.
fn names(title: &str) -> Vec<String> {
    let key = crate::rank::TitleKey::new(title);
    let mut v: Vec<String> =
        key.names.iter().map(|n| joined(&n.fold)).chain([joined(title)]).collect();
    v.retain(|n| !n.is_empty());
    v
}
/// Whether a line says nothing but the name of the song.
pub(crate) fn is_name(title: &str, line: &str) -> bool {
    names(title).contains(&joined(line))
}

/// `運命(さだめ)` → text `運命` with a reading.
/// Some sources write the reading of a whole word over its last kanji, からだじゅう over the 中 of 身体中.
fn widen_rubies(line: &mut RawLine) {
    let mut at = 0;
    // Kanji without a reading right before the word, and where they begin.
    let mut before = String::new();
    for w in &mut line.words {
        let n = w.text.chars().count();
        let kanji = n > 0 && w.text.chars().all(is_han);
        let kana = w.ruby.as_deref().map(|r| to_hiragana(r.trim()));
        if let Some(kana) = kana.filter(|k| kanji && !before.is_empty() && k.chars().all(is_kana)) {
            let whole = format!("{before}{}", w.text);
            if !ja::fits(&w.text, &kana) && ja::fits(&whole, &kana) {
                let len = whole.chars().count();
                line.rubies.push(RubySpan { start: at + n - len, len, reading: kana });
                w.ruby = None
            }
        }
        if kanji && w.ruby.is_none() {
            before.push_str(&w.text)
        } else {
            before.clear()
        }
        at += n
    }
}

fn extract_rubies(line: &mut RawLine) {
    let mut from = 0;
    loop {
        let cs: Vec<char> = line.text.chars().collect();
        let Some(open) = (from..cs.len()).find(|&i| matches!(cs[i], '(' | '（' | '《')) else {
            return;
        };
        let Some(close) = (open + 1..cs.len()).find(|&i| matches!(cs[i], ')' | '）' | '》'))
        else {
            return;
        };
        from = open + 1;
        let inner = &cs[open + 1..close];
        let base = (0..open).rev().take_while(|&i| is_han(cs[i])).count();
        let kana = !inner.is_empty() && inner.iter().all(|&c| is_kana(c));
        let vocalise =
            inner.len() >= 2 && inner.iter().all(|&c| c == inner[0] || c == 'ー' || c == 'っ');
        if base == 0 || !kana || vocalise || inner.len() > base * 5 {
            continue;
        }
        // The reading covers the kanji directly before it, not the whole run, when the run is long.
        let reading: String = inner.iter().collect();
        let len = (1..=base.min(4))
            .rev()
            .find(|&n| {
                let s: String = cs[open - n..open].iter().collect();
                crate::readings::ja::analyze(
                    &cs[open.saturating_sub(24)..open].iter().collect::<String>(),
                )
                .last()
                .is_some_and(|w| w.surface == s)
            })
            .unwrap_or(base.min(4));
        line.remove(open, close + 1);
        line.rubies.push(RubySpan { start: open - len, len, reading });
        from = open;
    }
}

/// Guesses whether a text line carries any sung content.
pub(crate) fn has_words(s: &str) -> bool {
    s.chars().any(|c| !matches!(class(c), Class::Space | Class::Punct | Class::Digit))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::RawLine;

    fn cleaned(text: &str) -> RawLyrics {
        let mut r = RawLyrics {
            title: Some("測試歌".into()),
            artist: Some("某歌手".into()),
            lines: text.lines().map(RawLine::text).collect(),
            ..Default::default()
        };
        clean(&mut r);
        r
    }
    #[test]
    fn rows_of_names_are_no_lyrics() {
        let mut r = RawLyrics {
            lines: vec![
                RawLine::text(r#"{"t":-1,"c":[{"tx":"作曲: "},{"tx":"某人"}]}"#),
                RawLine::text(r#"{"t":0,"c":[{"tx":"编曲: "},{"tx":"某人"}]}"#),
            ],
            ..Default::default()
        };
        clean(&mut r);
        assert!(r.lines.is_empty() && r.metadata["credit:作曲"] == ["某人"], "{r:?}");
    }
    /// Kugou puts "title - artist" into the first line, without the remarks in its own title.
    #[test]
    fn a_reading_over_the_last_kanji_belongs_to_the_word() {
        let word = |text: &str, ruby: Option<&str>| crate::types::RawWord {
            text: text.into(),
            ruby: ruby.map(Into::into),
            ..Default::default()
        };
        let line = RawLine::from_words(vec![
            word("身", None),
            word("体", None),
            word("中", Some("からだじゅう")),
            word("に", None),
            word("雨", None),
            word("音", Some("おと")),
        ]);
        let mut raw = RawLyrics { lines: vec![line], ..Default::default() };
        clean(&mut raw);
        let l = &raw.lines[0];
        assert_eq!(l.rubies, [RubySpan { start: 0, len: 3, reading: "からだじゅう".into() }]);
        assert_eq!((l.words[2].ruby.as_deref(), l.words[5].ruby.as_deref()), (None, Some("おと")));
    }

    #[test]
    fn headings_leave_out_what_the_database_adds() {
        let first = |title: &str, artist: &str, line: &str, ms: u32| {
            let mut r = RawLyrics {
                title: Some(title.into()),
                artist: Some(artist.into()),
                sync: SyncLevel::Line,
                lines: vec![RawLine::text(line), RawLine::text("風吹過窗邊")],
                ..Default::default()
            };
            r.lines[0].start_ms = Some(ms);
            r.lines[1].start_ms = Some(19_000);
            clean(&mut r);
            r.lines.len() == 1
        };
        for (title, artist, line) in [
            (
                "山谷の風 (山谷之风) (某ゲーム OPテーマ)",
                "Kaze (かぜ)",
                "山谷の風 (山谷之风) - Kaze",
            ),
            ("My Valley (《某剧》TV动画片头曲)", "Kaze", "My Valley - Kaze"),
            ("my valley -TVサイズ-", "Kaze", "my valley-TVサイズ- - Kaze"),
        ] {
            assert!(first(title, artist, line, 0), "{line}");
        }
        assert!(first("山谷の風 (山谷之风)", "Kaze", "山谷の風", 0));
        // Sung, for all that can be told from the text.
        assert!(!first("山谷の風 (山谷之风)", "Kaze", "山谷の風", 260));
        assert!(!first("山谷の風", "Kaze", "風 - 風", 0));
    }
    #[test]
    fn strips_credits_and_sections() {
        let r = cleaned(
            "測試歌 - 某歌手\n作詞：甲\n作曲 : 乙\n编曲/制作人：丙\nLyrics by: Someone\nMixing Engineer: Foo\n[Verse 1]\n風吹過窗邊\n[Chorus: 甲 & 乙]\n一起唱吧\n間奏\n(Repeat Chorus)\nla la la (x2)\n未经许可，不得翻唱或使用\nBass: Bar",
        );
        let t: Vec<_> = r.lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(t, ["風吹過窗邊", "一起唱吧", "la la la", "la la la"]);
        assert_eq!(
            r.sections.iter().map(|s| (s.kind, s.line)).collect::<Vec<_>>(),
            [(SectionKind::Verse, 0), (SectionKind::Chorus, 1), (SectionKind::Solo, 2)]
        );
        assert_eq!(r.lines[1].singer.as_deref(), Some("甲 & 乙"));
        assert!(r.metadata.keys().filter(|k| k.starts_with("credit:")).count() >= 5);
    }
    #[test]
    fn keeps_real_lyrics() {
        let src = "他說：別再等了\n歌聲飄過長街\nI said: hold on to me\nbridge over the river\nmusic plays all night\n我們的歌\n词不达意";
        assert_eq!(cleaned(src).lines.len(), 7);
    }
    /// Words of adverts and notices are ordinary words too. Alone they count only where notices
    /// stand.
    #[test]
    fn remark_words_inside_a_song() {
        let song = "窗外的燈一盞一盞熄滅\n你的微信頭像還是那片海\n我在訂閱別人的快樂\n沒有人替我點讚\n掃碼付了兩杯咖啡\nI see you singing live tonight\nyou might also like the rain\nembed\nThe End\n他對著鋼琴說：別走\nThe music said: stay a while\n街角又換了招牌\n最後一班車開走\n剩下我和影子";
        let r = cleaned(song);
        assert_eq!(r.lines.len(), song.lines().count(), "{:?}", r.metadata);
        // The same at the ends, and what no song says, anywhere.
        let r = cleaned(
            "歌词来自网络\n微信公众号：某某\n風吹過窗邊\n關注某某公眾號獲取更多\n一起唱吧\n街角又換了招牌\n未经许可，不得翻唱或使用\n最後一班車開走\n剩下我和影子\n點讚訂閱不迷路\nEND\nYou might also like\n12Embed",
        );
        assert_eq!(
            r.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
            ["風吹過窗邊", "一起唱吧", "街角又換了招牌", "最後一班車開走", "剩下我和影子"]
        );
    }
    #[test]
    fn inline_readings() {
        let r = cleaned("この運命(さだめ)を信じて\n夜空(ラララ)");
        assert_eq!(r.lines[0].text, "この運命を信じて");
        assert_eq!(r.lines[0].rubies, [RubySpan { start: 2, len: 2, reading: "さだめ".into() }]);
        assert_eq!(r.lines[1].text, "夜空(ラララ)");
    }
    #[test]
    fn instrumental_flag() {
        assert!(cleaned("纯音乐，请欣赏").instrumental);
    }
}
