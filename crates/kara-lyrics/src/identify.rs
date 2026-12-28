//! Naming a song nobody named: from a file name if it says anything, else from what was heard.

use crate::{
    rank::{Name, TitleKey, Version, name_similarity},
    service::LyricsService,
    text::{
        ChineseScript, Class, class, convert_chinese, detect_language, fold, line_language,
        similarity,
    },
    types::{HeardSegment, RawLyrics, SongQuery, SyncLevel},
    verify::{Verdict, Verification, VerifyOptions, from_heard, verify_with},
};
use futures::future::join_all;
use kara_core::{ApiError, Lang, LyricCandidate, LyricOrigin};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, sync::LazyLock};

/// From here on a guess matched as a whole song and can be filled in without asking.
pub const IDENTIFIED: f32 = 0.75;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SongGuess {
    pub title: String,
    pub artist: String,
    pub origin: LyricOrigin,
    pub duration_ms: Option<u32>,
    /// 0–1 that this is the song. Based on the whole text, then on length.
    pub confidence: f32,
    /// Other singers have the same lyrics at about this length (or the length is unknown),
    /// so the artist is only a suggestion even when the title is certain.
    pub artist_uncertain: bool,
    pub candidate: LyricCandidate,
    /// Cleaned, ready for `choose` or `verify`.
    pub lyrics: RawLyrics,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Identified {
    /// Best first, at most five, one per title and artist.
    pub guesses: Vec<SongGuess>,
    /// How many phrases were sent out.
    pub phrases: usize,
    /// Sources that failed. No guesses and no errors means the song is not known there.
    pub errors: Vec<(LyricOrigin, ApiError)>,
}

const MAX_PHRASES: usize = 5;
const MAX_FETCH: usize = 8;

pub(crate) async fn identify(
    service: &LyricsService,
    heard: &[HeardSegment],
    lang: Lang,
    duration_ms: Option<u32>,
) -> Identified {
    let mut out = Identified::default();
    let mut found: Vec<Found> = Vec::new();
    for (n, phrase) in pick_phrases(heard, lang).into_iter().enumerate() {
        // Three phrases normally do; go on only while no title stands out.
        if n >= 3 && groups(&found, duration_ms).first().is_some_and(|g| g.phrases >= 2) {
            break;
        }
        let answers = service.search_text(&phrase).await;
        if answers.is_empty() {
            break;
        }
        out.phrases += 1;
        for (origin, r) in answers {
            match r {
                Ok(list) => {
                    for (rank, c) in list.into_iter().enumerate() {
                        let w = 1.0 / (rank as f32 + 3.0);
                        match found
                            .iter_mut()
                            .find(|f| f.c.origin == c.origin && f.c.external_id == c.external_id)
                        {
                            Some(f) => {
                                f.weight += w;
                                f.phrases.insert(n);
                            }
                            None => found.push(Found {
                                key: TitleKey::new(&c.title),
                                c,
                                weight: w,
                                phrases: HashSet::from([n]),
                            }),
                        }
                    }
                }
                Err(e) => {
                    if !out.errors.iter().any(|x| x.0 == origin) {
                        out.errors.push((origin, e.into()));
                    }
                }
            }
        }
    }

    // Likely titles take turns, each offering its version of the best-fitting length first.
    let groups = groups(&found, duration_ms);
    let mut queue: Vec<LyricCandidate> = Vec::new();
    for depth in 0..4 {
        for g in groups.iter().take(4) {
            queue.extend(g.members.get(depth).map(|&i| found[i].c.clone()));
        }
    }
    queue.truncate(MAX_FETCH);
    let opt = VerifyOptions { duration_ms, ..Default::default() };
    let mut guesses: Vec<SongGuess> = Vec::new();
    for batch in queue.chunks(4) {
        for (c, r) in batch.iter().zip(join_all(batch.iter().map(|c| service.fetch(c))).await) {
            let raw = match r {
                Ok(raw) if !raw.lines.is_empty() => raw,
                _ => continue,
            };
            let v = verify_with(&raw, heard, lang, &opt);
            let confidence = confidence(&v, duration_ms, c.duration_ms);
            guesses.push(SongGuess {
                title: c.title.clone(),
                artist: c.artist.clone(),
                origin: c.origin,
                duration_ms: c.duration_ms,
                confidence,
                artist_uncertain: true,
                candidate: c.clone(),
                lyrics: raw,
            });
        }
        if guesses.iter().any(|g| g.confidence >= 0.9) {
            break;
        }
    }
    finish(&mut guesses, &found, duration_ms);
    out.guesses = guesses;
    out
}

struct Found {
    c: LyricCandidate,
    key: TitleKey,
    weight: f32,
    phrases: HashSet<usize>,
}

struct Group {
    /// Indices into `found`, best length first.
    members: Vec<usize>,
    phrases: usize,
    weight: f32,
}

fn same_title(a: &TitleKey, b: &TitleKey) -> bool {
    a.names.iter().take(1).any(|x| b.names.iter().any(|y| name_similarity(x, y) > 0.88))
        || b.names.iter().take(1).any(|y| a.names.iter().any(|x| name_similarity(x, y) > 0.88))
}

fn length_gap(a: Option<u32>, b: Option<u32>) -> Option<u32> {
    Some(a?.abs_diff(b?))
}

/// Candidates by title: covers and re-releases of one song support each other.
fn groups(found: &[Found], duration_ms: Option<u32>) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    for (i, f) in found.iter().enumerate() {
        match out.iter_mut().find(|g| same_title(&found[g.members[0]].key, &f.key)) {
            Some(g) => g.members.push(i),
            None => out.push(Group { members: vec![i], phrases: 0, weight: 0.0 }),
        }
    }
    for g in &mut out {
        let all: HashSet<usize> =
            g.members.iter().flat_map(|&i| found[i].phrases.iter().copied()).collect();
        g.phrases = all.len();
        g.weight = g.members.iter().map(|&i| found[i].weight).sum();
        let altered = |i: usize| {
            found[i].key.versions.iter().any(|v| {
                matches!(
                    v,
                    Version::Remix | Version::SpedUp | Version::Slowed | Version::Instrumental
                )
            })
        };
        // Within three seconds is the same recording for our purpose; then trust the search.
        g.members.sort_by(|&a, &b| {
            let gap =
                |i: usize| length_gap(duration_ms, found[i].c.duration_ms).unwrap_or(30_000) / 3000;
            altered(a)
                .cmp(&altered(b))
                .then(gap(a).cmp(&gap(b)))
                .then(found[b].weight.total_cmp(&found[a].weight))
        });
    }
    out.sort_by(|a, b| b.phrases.cmp(&a.phrases).then(b.weight.total_cmp(&a.weight)));
    out
}

fn confidence(v: &Verification, want: Option<u32>, got: Option<u32>) -> f32 {
    if v.verdict == Verdict::Reject {
        return (v.score * 0.5).min(0.2);
    }
    // 0.42 is the least that is kept as the same lyrics; heavy recognition errors on the
    // right song still give about 0.6.
    let text = 0.55 + ((v.fit - 0.42) / 0.25).clamp(-0.4, 1.0) * 0.35;
    let length = match length_gap(want, got) {
        Some(0..=3000) => 0.1,
        Some(3001..=12_000) => 0.04,
        // The database has the full song, the recording is a TV size.
        Some(_) if v.is_cut() && want < got => 0.0,
        Some(_) => -0.03,
        None => 0.0,
    };
    (text + length).clamp(0.0, 1.0)
}

fn finish(guesses: &mut Vec<SongGuess>, found: &[Found], duration_ms: Option<u32>) {
    let sync = |g: &SongGuess| match g.lyrics.sync {
        SyncLevel::None => 0,
        SyncLevel::Line => 1,
        SyncLevel::Word => 2,
    };
    // Equal text: closest length, then finest timing.
    guesses.sort_by(|a, b| {
        let gap = |g: &SongGuess| length_gap(duration_ms, g.duration_ms).unwrap_or(u32::MAX) / 1500;
        ((b.confidence * 20.0).round())
            .total_cmp(&(a.confidence * 20.0).round())
            .then(gap(a).cmp(&gap(b)))
            .then(sync(b).cmp(&sync(a)))
            .then(b.confidence.total_cmp(&a.confidence))
    });
    let mut seen: Vec<(TitleKey, Name)> = Vec::new();
    guesses.retain(|g| {
        let (k, a) = (TitleKey::new(&g.title), Name::new(&g.artist));
        let new = !seen.iter().any(|(t, b)| same_title(t, &k) && name_similarity(&a, b) > 0.8);
        if new {
            seen.push((k, a));
        }
        new
    });
    // A rejected text is no suggestion.
    guesses.retain(|g| g.confidence > 0.2);
    guesses.truncate(5);
    for g in guesses.iter_mut() {
        let (key, artist) = (TitleKey::new(&g.title), Name::new(&g.artist));
        let close = length_gap(duration_ms, g.duration_ms).is_some_and(|d| d <= 3000);
        g.artist_uncertain = !close
            || found.iter().any(|f| {
                length_gap(duration_ms, f.c.duration_ms).is_some_and(|d| d <= 3000)
                    && same_title(&f.key, &key)
                    && {
                        let other = Name::new(&f.c.artist);
                        name_similarity(&artist, &other) < 0.6
                    }
            });
    }
}

/// Characters and words found in every other song: they say nothing about which one it is.
const COMMON: &str = "的了我你他她是在不有這这個个一人們们來来就都也很好沒没會会要想說说愛爱心到着著和那麼么什為为讓让再還还能可以去過过上下中大小天日時时如果因所但只把被給给誰谁多少自己世界今夜晚夢梦手眼淚泪永遠远君僕私何空今見思言気持唔係喺嘅冇";
const COMMON_WORDS: &[&str] = &[
    "the",
    "a",
    "an",
    "and",
    "or",
    "but",
    "i",
    "you",
    "me",
    "my",
    "your",
    "we",
    "us",
    "our",
    "it",
    "is",
    "are",
    "was",
    "be",
    "am",
    "im",
    "to",
    "of",
    "in",
    "on",
    "at",
    "for",
    "with",
    "this",
    "that",
    "so",
    "no",
    "not",
    "dont",
    "do",
    "all",
    "just",
    "oh",
    "yeah",
    "baby",
    "love",
    "la",
    "hey",
    "ooh",
    "ah",
    "want",
    "know",
    "go",
    "come",
    "never",
    "can",
    "cant",
    "will",
    "when",
    "if",
    "its",
    "ill",
    "one",
    "now",
    "time",
    "night",
    "day",
    "나",
    "너",
    "내",
    "네",
    "난",
    "넌",
    "널",
    "날",
    "나는",
    "너는",
    "나의",
    "너의",
    "우리",
    "사랑",
    "사랑해",
    "그대",
    "이",
    "그",
    "더",
    "안",
];

/// How much a phrase tells: confident, long enough, uncommon and varied.
fn telling(text: &str, conf: f32) -> f32 {
    let cs: Vec<char> =
        text.chars().filter(|c| !matches!(class(*c), Class::Space | Class::Punct)).collect();
    if cs.is_empty() {
        return 0.0;
    }
    let variety = cs.iter().collect::<HashSet<_>>().len() as f32 / cs.len() as f32;
    let spaced = cs.iter().filter(|c| matches!(class(**c), Class::Letter | Class::Hangul)).count()
        * 2
        > cs.len();
    let content = if spaced {
        let f = fold(text);
        let words: Vec<String> = f
            .split_whitespace()
            .map(|w| w.chars().filter(|c| c.is_alphanumeric()).collect())
            .collect();
        let hangul = cs.iter().any(|c| class(*c) == Class::Hangul);
        words.iter().filter(|w| !COMMON_WORDS.contains(&w.as_str())).count() as f32
            / if hangul { 4.0 } else { 5.0 }
    } else {
        // Kanji carry the meaning in Japanese; kana count a little.
        cs.iter()
            .map(|c| {
                if class(*c) == Class::Kana {
                    0.25
                } else if COMMON.contains(*c) {
                    0.2
                } else {
                    1.0
                }
            })
            .sum::<f32>()
            / 6.0
    };
    conf * conf * content.min(1.3) * (0.4 + 0.6 * variety)
}

/// Three to five short phrases worth searching for, best first, from different places.
pub(crate) fn pick_phrases(heard: &[HeardSegment], lang: Lang) -> Vec<String> {
    let lines = from_heard(heard, lang);
    let texts: Vec<String> = lines
        .iter()
        .map(|l| l.tokens.iter().map(|t| t.text.as_str()).collect::<String>())
        .collect();
    let folded: Vec<String> = texts.iter().map(|t| fold(t)).collect();
    let main = if lang == Lang::Unknown { detect_language(&texts.join("\n")).lang } else { lang };
    let mut all: Vec<(f32, usize, String)> = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        // Sung several times: a hook, often shared between songs.
        let repeats = folded
            .iter()
            .enumerate()
            .filter(|(j, f)| *j != i && similarity(f, &folded[i]) > 0.75)
            .count();
        let spaced = matches!(line_language(&texts[i], main), Lang::En | Lang::Ko | Lang::Other);
        // Tokens are characters in Chinese and Japanese, words or syllables elsewhere.
        let (least, most) = match line_language(&texts[i], main) {
            Lang::Ko => (6, 14),
            _ if spaced => (4, 9),
            Lang::Ja => (7, 16),
            _ => (5, 12),
        };
        let n = l.tokens.len();
        if n < least {
            continue;
        }
        let mut best: Option<(f32, String)> = None;
        for a in 0..=n - least {
            // Whole words only.
            if a > 0 && spaced && !l.tokens[a - 1].text.ends_with(char::is_whitespace) {
                continue;
            }
            for b in a + least..=n.min(a + most) {
                if b < n && spaced && !l.tokens[b - 1].text.ends_with(char::is_whitespace) {
                    continue;
                }
                let t = &l.tokens[a..b];
                let text: String = t.iter().map(|t| t.text.as_str()).collect();
                let worst = t.iter().map(|t| t.confidence).fold(1.0, f32::min);
                let mean = t.iter().map(|t| t.confidence).sum::<f32>() / t.len() as f32;
                let s = telling(&text, 0.5 * worst + 0.5 * mean);
                if best.as_ref().is_none_or(|x| s > x.0) {
                    best = Some((s, text));
                }
            }
        }
        if let Some((s, t)) = best {
            all.push((s / (1.0 + 0.5 * repeats as f32), i, t));
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<(usize, String)> = Vec::new();
    // First from lines apart from each other, then from anywhere.
    for apart in [3, 1] {
        for (s, i, t) in &all {
            if out.len() < MAX_PHRASES
                && *s > 0.05
                && out
                    .iter()
                    .all(|(j, u)| i.abs_diff(*j) >= apart && similarity(&fold(t), &fold(u)) < 0.6)
            {
                out.push((*i, t.clone()));
            }
        }
    }
    out.into_iter()
        .map(|(_, t)| {
            // The sources store Chinese lyrics in Simplified.
            let t = if matches!(line_language(&t, main), Lang::Zh | Lang::Yue | Lang::Nan) {
                convert_chinese(&t, ChineseScript::Simplified)
            } else {
                t
            };
            t.split(|c: char| {
                c.is_whitespace() || matches!(class(c), Class::Punct) && c != '\'' && c != '’'
            })
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
        })
        .collect()
}

macro_rules! re {
    ($name:ident, $re:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).expect(stringify!($name)));
    };
}
re!(
    EXTENSION,
    r"(?i)\.(mp3|m4a|m4b|mp4|m4v|flac|wav|wave|ogg|oga|opus|aac|wma|aif|aiff|ape|alac|mkv|webm|mov|avi|flv|ts|mka|ac3|dsf|dff)$"
);
re!(YT_SUFFIX, r"\s*[\[\-_(]\s*(?:[A-Za-z0-9_-]{11}|BV[A-Za-z0-9]{10})\s*[\])]?\s*$");
// "07 Name", "7. Name", "2-07 Name", but not "99 Luftballons" or "7 Rings".
re!(
    TRACK_NO,
    r"^\s*(?:(?:\d{1,2}\s*-\s*\d{1,3}|\d{1,3})\s*[.\-_、)\]]\s*|(?:\d{1,2}\s*-\s*\d{1,3}|0\d{1,2})\s+)(?:\d{1,3}\s*[.\-_、]\s*)?"
);
re!(COPY_NO, r"\s*(?:\(\d{1,3}\)|（\d{1,3}）|- ?(?:copy|副本|複製)|\(copy\))\s*$");
re!(
    GENERIC,
    r"(?x)\b(audio|video|music|song|sound|track|title|artist|unknown|untitled|recording|record|rec|voice|vocals?|memo|new|file|media|output|out|input|download(s|ed)?|export(ed)?|final|mix(down)?|master|temp|tmp|test|sample|demo|copy|clip|img|vid|mov|dsc|pxl|aud|ptt|wa|whatsapp|screen|capture|bounce|project|default|videoplayback|playback|stereo|mono|kbps|k|hz|mp3|mp4|m4a|wav|flac|full|hd|the|no|of|by|my|cd|disc|side)\b
    |新?(錄音|录音|録音)|音檔|音档|音频|音訊|音讯|音樂|音乐|歌曲|歌手|歌|影片|視頻|视频|未命名|無題ファイル|新しい|新增|新規|新建|下載|下载|檔案|文件|ファイル|オーディオ|トラック|曲目|語音|语音|備忘錄|备忘录|ボイスメモ|音声|動画|測試|测试|テスト|副本|未知|専輯|专辑|標題|标题|音軌|音轨|녹음|음악|파일|제목\ 없음|동영상"
);
re!(MASH, r"^(?:asd|qwe|zxc|qaz|sdf|fgh|jkl|hjk|wer)");

/// The part of a file name that could be a title, if there is one.
fn useful_name(name: &str) -> Option<String> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let s = EXTENSION.replace(base, "").into_owned();
    // Only an id with a digit, or mixed case, is one: "-remembrance" is not.
    let s = match YT_SUFFIX.find(&s) {
        Some(m)
            if m.start() > 0
                && looks_like_id(m.as_str().trim_matches(|c: char| " []()-_".contains(c))) =>
        {
            s[..m.start()].to_string()
        }
        _ => s,
    };
    let s = COPY_NO.replace(&s, "").into_owned();
    let s = if s.contains(' ') { s } else { s.replace('_', " ") };
    let s = TRACK_NO.replace(&s, "").trim().to_string();
    // Folding turns katakana into hiragana, so look before and after.
    let plain = s.replace(['_', '.', '-'], " ").to_lowercase();
    let plain = GENERIC.replace_all(&plain, " ");
    let rest = GENERIC.replace_all(&fold(&plain), " ").into_owned();
    let told = rest.split_whitespace().any(says_something);
    told.then_some(s)
}

fn looks_like_id(s: &str) -> bool {
    let has = |f: fn(&char) -> bool| s.chars().any(|c| f(&c));
    // YouTube ids have 11 characters, Bilibili ids 12.
    matches!(s.len(), 11 | 12)
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && has(char::is_ascii_uppercase)
        && has(char::is_ascii_lowercase)
        && (has(char::is_ascii_digit)
            || s[1..].chars().filter(char::is_ascii_uppercase).count() >= 3)
}

/// `word` is folded: lower case, no accents.
fn says_something(word: &str) -> bool {
    let cs: Vec<char> = word.chars().filter(|c| c.is_alphanumeric()).collect();
    let letters = cs.iter().filter(|c| c.is_alphabetic()).count();
    if letters == 0 {
        return false;
    }
    if cs.iter().any(|c| matches!(class(*c), Class::Han | Class::Kana | Class::Hangul)) {
        return cs.len() < 3 || cs.iter().collect::<HashSet<_>>().len() > 1;
    }
    let distinct = cs.iter().collect::<HashSet<_>>().len();
    let digits = cs.len() - letters;
    let hex = cs.len() >= 8 && cs.iter().all(char::is_ascii_hexdigit);
    let vowels = cs.iter().filter(|c| "aeiouy".contains(**c)).count();
    letters >= 2
        && distinct >= 2
        && !hex
        && digits * 3 < cs.len().max(4)
        && !(word.is_ascii() && (vowels == 0 || vowels * 7 < letters))
        && !MASH.is_match(word)
}

/// Whether a file name says anything about the song. `audio.mp3`, `Track 01`, `錄音 (3)`, numbers,
/// dates, ids and keyboard mash do not.
pub fn is_meaningful_name(name: &str) -> bool {
    useful_name(name).is_some_and(|s| !looks_like_id(&s))
}

/// Query from a file name, or `None` when it says nothing.
pub fn query_from_file_name(name: &str) -> Option<SongQuery> {
    let s = useful_name(name).filter(|s| !looks_like_id(s))?;
    Some(SongQuery::from_video_title(&s, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HeardToken, LyricsError, RawLine, Result, providers::LyricProvider};
    use async_trait::async_trait;
    use std::{
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::Duration,
    };

    #[test]
    fn file_names() {
        for n in [
            "audio.mp3",
            "aaa.mp3",
            "Track 01.wav",
            "track_12.flac",
            "錄音.m4a",
            "錄音 (3).m4a",
            "新录音 5.m4a",
            "ボイスメモ.m4a",
            "12345.mp3",
            "2024-05-01 12.33.10.mp3",
            "New Recording 7.m4a",
            "IMG_2041.MOV",
            "VID_20240501_123310.mp4",
            "dQw4w9WgXcQ.webm",
            "3f2a9c1b7d6e4f00.mp3",
            "550e8400-e29b-41d4-a716-446655440000.mp3",
            "asdfgh.mp3",
            "xkcdqz.mp3",
            "videoplayback.mp4",
            "untitled.wav",
            "未命名.mp3",
            "1.mp3",
            "",
            ".mp3",
            "output_final (1).wav",
            "C:\\music\\audio.mp3",
            "音訊 1.wav",
            "新規ファイル.wav",
            "未知歌手 - 音軌 3.mp3",
            "Unknown Artist - Track 3.mp3",
        ] {
            assert!(!is_meaningful_name(n), "{n}");
        }
        for (n, title, artist) in [
            ("山谷的風.mp3", "山谷的風", None),
            ("03. 山谷的風.flac", "山谷的風", None),
            ("某歌手 - 山谷的風 [aB3dE5gH7jK].webm", "山谷的風", Some("某歌手")),
            ("Some_Band_-_Paper_Boats.mp3", "Paper Boats", Some("Some Band")),
            ("01 - Paper Boats (1).mp3", "Paper Boats", None),
            ("/home/x/春の歌.wav", "春の歌", None),
            ("Some Band - 30K Lanterns.mp3", "30K Lanterns", Some("Some Band")),
            ("30K Lanterns 320k.mp3", "30K Lanterns 320k", None),
            // A number is part of the name unless it is written like the number of a track.
            ("99 Lanterns.mp3", "99 Lanterns", None),
            ("7 Rivers - Some Band.mp3", "Some Band", Some("7 Rivers")),
            ("07 Paper Boats.mp3", "Paper Boats", None),
            ("12 - Paper Boats.mp3", "Paper Boats", None),
        ] {
            let q = query_from_file_name(n).unwrap_or_else(|| panic!("{n}"));
            assert_eq!((q.title.as_str(), q.artist.as_deref()), (title, artist), "{n}");
        }
    }

    const SONG: &[&str] = &[
        "風箏掛在老榕樹的枝頭",
        "弟弟踮著腳尖伸長了手",
        "我愛你我愛你",
        "鐵皮屋頂曬著蘿蔔乾",
        "阿婆搖著蒲扇趕走蒼蠅",
        "收音機報著颱風的路徑",
        "我愛你我愛你",
        "雜貨店的彈珠汽水瓶",
        "咕嚕一聲吞下整個暑假",
    ];
    const OTHER: &[&str] = &[
        "風箏掛在老榕樹的枝頭",
        "霓虹閃爍在十字路口",
        "計程車載走最後的旅客",
        "我愛你我愛你",
        "便利店的咖啡已經冷透",
        "加班的燈還亮在十九樓",
        "鍵盤敲碎了整個星期五",
        "電梯數著回家的樓層",
    ];

    fn sing(lines: &[&str]) -> Vec<HeardSegment> {
        lines
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let s = 5000 + i as u32 * 4000;
                let tokens = l
                    .chars()
                    .enumerate()
                    .map(|(k, c)| HeardToken {
                        text: c.to_string(),
                        start_ms: s + k as u32 * 300,
                        end_ms: s + k as u32 * 300 + 280,
                        confidence: 0.95,
                    })
                    .collect();
                HeardSegment {
                    start_ms: s,
                    end_ms: s + 3500,
                    text: (*l).to_string(),
                    tokens,
                    lang: Lang::Zh,
                }
            })
            .collect()
    }

    /// Sixty seconds of a long song: the lyrics fit, although most of them are not sung.
    #[test]
    fn a_short_version_is_identified() {
        let raw = RawLyrics {
            lines: SONG
                .iter()
                .chain(&OTHER[1..])
                .chain(&[
                    "磚窯的煙囪不再冒煙",
                    "駱駝刺長滿了舊鐵軌",
                    "郵差的綠色腳踏車",
                    "停在褪色的門牌底下",
                    "祖父的懷錶停在七點",
                    "漁港的吊車睡著了",
                    "鹽田倒映著候鳥",
                    "渡輪鳴笛離開碼頭",
                ])
                .map(|l| RawLine::text(*l))
                .collect(),
            ..Default::default()
        };
        let of = |heard: &[&str]| {
            let v = verify_with(
                &raw,
                &sing(heard),
                Lang::Zh,
                &VerifyOptions { duration_ms: Some(45_000), ..Default::default() },
            );
            confidence(&v, Some(45_000), Some(250_000))
        };
        assert!(of(SONG) >= IDENTIFIED, "{}", of(SONG));
        assert!(
            of(&[
                "計程車載走最後的旅客",
                "我愛你我愛你",
                "蜻蜓停在生鏽的欄杆",
                "午後的雷雨敲打鐵窗",
                "巷口的麵攤收起燈籠",
                "月台廣播著陌生站名"
            ]) <= 0.2
        );
    }

    #[test]
    fn phrases_are_telling() {
        let p = pick_phrases(&sing(SONG), Lang::Zh);
        assert!((3..=MAX_PHRASES).contains(&p.len()), "{p:?}");
        assert!(
            p.iter().all(|x| !x.contains("我爱你") && (5..=12).contains(&x.chars().count())),
            "{p:?}"
        );
        // Unsure words stay out.
        let mut h = sing(SONG);
        for t in &mut h[0].tokens[..3] {
            t.confidence = 0.1;
        }
        assert!(pick_phrases(&h, Lang::Zh).iter().all(|x| !x.contains("风筝")));
        assert!(pick_phrases(&[], Lang::Unknown).is_empty());
    }

    struct Lib(Arc<AtomicUsize>);
    #[async_trait]
    impl LyricProvider for Lib {
        fn origin(&self) -> LyricOrigin {
            LyricOrigin::Netease
        }
        async fn search(&self, _: &SongQuery) -> Result<Vec<LyricCandidate>> {
            Ok(vec![])
        }
        fn searches_text(&self) -> bool {
            true
        }
        async fn search_text(&self, _: &str) -> Result<Vec<LyricCandidate>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            let c = |id: &str, t: &str, a: &str, d| {
                crate::providers::candidate(
                    LyricOrigin::Netease,
                    id.into(),
                    t.into(),
                    a.into(),
                    Some(d),
                )
            };
            Ok(vec![
                c("other", "十九樓", "甲", 200_000),
                c("cover", "暑假", "翻唱者", 260_000),
                c("song", "暑假", "原唱", 200_500),
                c("gone", "消失", "乙", 200_000),
            ])
        }
        async fn fetch(&self, id: &str) -> Result<RawLyrics> {
            let text = match id {
                "other" => OTHER,
                "gone" => return Err(LyricsError::NotFound),
                _ => SONG,
            };
            Ok(RawLyrics {
                lines: text.iter().map(|l| RawLine::text(*l)).collect(),
                ..Default::default()
            })
        }
    }

    #[tokio::test]
    async fn whole_song_decides_then_length() {
        let calls = Arc::new(AtomicUsize::new(0));
        let s = LyricsService::with_providers(
            vec![Arc::new(Lib(calls.clone()))],
            Duration::from_secs(1),
        );
        let r = s.identify(&sing(SONG), Lang::Zh, Some(200_000)).await;
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        assert_eq!((r.guesses[0].title.as_str(), r.guesses[0].artist.as_str()), ("暑假", "原唱"));
        assert!(r.guesses[0].confidence >= IDENTIFIED && !r.guesses[0].artist_uncertain);
        assert!(r.guesses.iter().all(|g| g.title != "十九樓"), "one shared line is not the song");
        // Unknown length: the title stays certain, the singer does not.
        let r = s.identify(&sing(SONG), Lang::Zh, None).await;
        assert!(r.guesses[0].confidence >= IDENTIFIED && r.guesses[0].artist_uncertain);
        // A TV size: five of the nine lines. The length says nothing, so the singer stays open.
        let r = s.identify(&sing(&SONG[..5]), Lang::Zh, Some(28_000)).await;
        assert!(
            r.guesses[0].title == "暑假"
                && r.guesses[0].confidence >= IDENTIFIED
                && r.guesses[0].artist_uncertain,
            "{:?}",
            r.guesses.iter().map(|g| (&g.title, g.confidence)).collect::<Vec<_>>()
        );
        // A song the library does not have.
        let r = s
            .identify(
                &sing(&[
                    "磚窯的煙囪不再冒煙",
                    "駱駝刺長滿了舊鐵軌",
                    "郵差的綠色腳踏車",
                    "停在褪色的門牌底下",
                    "祖父的懷錶停在七點",
                ]),
                Lang::Zh,
                Some(200_000),
            )
            .await;
        assert!(r.guesses.is_empty());
    }
}
