//! Matching a query against provider results: title and artist similarity across scripts
//! and readings, version words (Live, Remix, TV size…) and duration.

use crate::{
    readings,
    text::{Class, class, fold, similarity},
    types::SongQuery,
};
use kara_core::LyricCandidate;
use regex::Regex;
use std::{collections::BTreeSet, sync::LazyLock};

/// What kind of recording a title says it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Version {
    Live,
    Remix,
    Cover,
    Instrumental,
    Acoustic,
    /// Shortened broadcast edit.
    TvSize,
    SpedUp,
    Slowed,
    Demo,
    /// The same melody with other words.
    Mandarin,
    Cantonese,
    Taiwanese,
    Japanese,
    Korean,
    English,
    /// Recorded again: "2024 版", "Someone's Version".
    Remake,
}

macro_rules! re {
    ($name:ident, $re:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).expect(stringify!($name)));
    };
}
re!(LIVE, r"\blive\b|现场|演唱会|音乐会|らいぶ|\bconcert\b|라이브|\btour\b");
re!(REMIX, r"\bremix\b|\bmix\b|\bdj\b|りみっくす|\bedm\b|混音版|\bbootleg\b|\bmashup\b");
re!(COVER, r"\bcover(ed)?\b|翻唱|歌ってみた|うたってみた|カバー|かばー|翻自|커버");
re!(
    INST,
    r"\binst(rumental)?\b|伴奏|\boff ?vocal\b|\bkaraoke\b|からおけ|纯音乐|\bbgm\b|반주|\bbacking track\b|\bguide melody\b"
);
re!(ACOUSTIC, r"\bacoustic\b|不插电|\bunplugged\b|\bpiano ver|弾き语り|あこーすてぃっく");
re!(TV, r"\btv ?(size|edit|ver)|てれびさいず|\bshort ver|\bopening ver|\btv ?さいず");
re!(FAST, r"\bsped ?up\b|\bspeed ?up\b|\bnightcore\b|加速版");
re!(SLOW, r"\bslowed\b|减速版|\bdaycore\b");
re!(DEMO, r"\bdemo\b|小样");
re!(
    MANDARIN,
    r"(国语|华语|中文|中国[语語]|중국어)\s*(版|ver\b|version|ばーじょん|버전)|\b(chinese|mandarin) ver"
);
re!(CANTONESE, r"(粤语|广东话|广东语)\s*(版|ver\b|version)|\bcantonese ver");
re!(TAIWANESE, r"(台语|闽南语)\s*(版|ver\b|version)|\btaiwanese ver");
re!(
    JAPANESE,
    r"(日[语語]|日文|日本[语語]|일본어)\s*(版|ver\b|version|ばーじょん|버전)|\bjapanese ver"
);
re!(
    KOREAN,
    r"(韩[语語]|韩文|韩国[语語]|韓国語|한국어)\s*(版|ver\b|version|ばーじょん|버전)|\bkorean ver"
);
re!(ENGLISH, r"(英[语語]|英文|영어)\s*(版|ver\b|version|ばーじょん|버전)|\benglish ver");
re!(
    REMAKE,
    r"\b(19|20)\d{2}\s*(ver\b|version|重?制?版)|\p{L}['’ ]?s ver(sion)?\b|\bre-?recorded\b"
);
re!(BRACKET, r"[\(（\[［【〔<＜]([^\)）\]］】〕>＞]*)[\)）\]］】〕>＞]");
// These words are a remark only at the end, or before one of `VERSION_NOTE`: "Live Forever" and
// "Cover Me" are names.
re!(
    VERSION_WORD,
    r"^(live|concert|tour|remix|mix|dj|edm|bootleg|mashup|covered|cover|inst|instrumental|karaoke|bgm|acoustic|unplugged|nightcore|slowed|daycore|demo|らいぶ|かばー|からおけ|あこーすてぃっく|라이브|커버|반주)$"
);
re!(
    VERSION_NOTE,
    r"^\s*($|ver\b|version\b|edit\b|at\b|from\b|session|take\b|mix\b|remix\b|performance\b|video\b|clip\b|audio\b|\d|版|ばーじょん|버전)"
);
re!(
    FEAT,
    r"(?i)\s*[\(（\[]?\s*\b(?:feat\.?|ft\.?|featuring)\s+([^\)）\]\-–|]+)[\)）\]]?|\s*[\(（\[]\s*with\s+([^\)）\]]+)[\)）\]]"
);
// Between artists, unlike in a title, "with" always joins two names.
re!(
    ARTIST_FEAT,
    r"(?i)\s*[\(（\[]?\s*\b(?:feat\.?|ft\.?|featuring|with)\s+([^\)）\]\-–|]+)[\)）\]]?"
);
// A name with its translation behind it, often without a space: "楓Maple Leaf", "夜曲Nocturne". One
// Latin word must look like one, or "LOVEマシーン" would be a translation as well.
re!(
    TRANSLATED,
    r"^\s*([\p{Han}\p{Hiragana}\p{Katakana}\p{Hangul}ー]+)\s*([A-Za-z][A-Za-z'’.]*(?:\s+[A-Za-z'’.]+)+)\s*$|^\s*(\p{Han}+)\s*([A-Z][a-z]{5,})\s*$"
);
re!(QUOTED, r"[「『《]([^」』》]{1,60})[」』》]");
re!(
    NOISE,
    r"(?ix)\b(official|music\ video|lyrics?\ video|lyrics?|video|audio|visuali[sz]er|m/?v|hd|hq|4k|1080p|60fps|full\ ver(sion|\.)?|full|color\ coded|teaser|performance|clip|remaster(ed)?(\ \d{4})?|eng(lish)?\ sub|sub|cc|topic|vevo|stereo|hi-?res|flac)\b
    |官方|完整版|高清|高音质|高音質|动态歌词|動態歌詞|歌词版|歌詞版|歌词|歌詞|字幕|中字|中文字幕|无损|無損|超清|首播|正式版|主題曲|主题曲|片尾曲|片頭曲|片头曲|插曲|ミュージックビデオ|フル|歌詞付き|가사|공식"
);

// The same words in plain text, where they may be part of the name. Cut for certain:
re!(
    TAIL,
    r"(?ix)(?:^|[^\p{L}\p{N}]+|(?P<cjk>[\p{Han}\p{Hiragana}\p{Katakana}\p{Hangul}ー]))
    (?:official\s+(?:(?:music|lyrics?|hd|4k)\s+)*(?:video|audio|visuali[sz]er|m/?v|clip)|(?:music|lyrics?)\s+video|visuali[sz]er|m/?v|hd|hq|[48]k|\d{3,4}p|60fps|full\s+ver(?:sion)?|colou?r\s+coded(?:\s+lyrics)?
    |(?:\d{4}\s+)?remaster(?:ed)?(?:\s+\d{4})?|eng(?:lish)?\s+sub(?:s|titles)?|hi-?res|flac|官方\s*(?:m/?v)?|歌词|歌詞|字幕|가사|공식)[^\p{L}\p{N}]*$"
);
re!(
    TAIL_CJK,
    r"(?i)(?:官方\s*(?:m/?v|版|完整版)|完整版|高清版?|高音[质質]|动态歌词|動態歌詞|歌[词詞]版|歌詞付き|中文字幕|无损|無損|超清|正式版|ミュージックビデオ)[^\p{L}\p{N}]*$"
);
re!(
    HEAD,
    r"(?i)^[^\p{L}\p{N}]*(?:m/?v|(?:official\s+)?(?:music|lyrics?)\s+video|official\s+(?:video|audio|m/?v)|官方\s*m/?v)[^\p{L}\p{N}]+"
);
/// Said about a recording, but also how names end: "Radio Video", "Half Full", "我的 主題曲".
const DOUBTFUL: &str = r"official|video|audio|lyrics?|full(?:\s+(?:size|song|audio))?|teaser|performance|clip|sub|cc|topic|vevo|stereo";
static DOUBTFUL_TAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"(?i)(?:(?:[^\p{{L}}\p{{N}}]+|(?P<cjk>[\p{{Han}}\p{{Hiragana}}\p{{Katakana}}\p{{Hangul}}ー]))(?:{DOUBTFUL})|[^\p{{L}}\p{{N}}ー]+(?:フル|主[題题]曲|片[尾头頭]曲|插曲|首播|中字))[^\p{{L}}\p{{N}}]*$")).expect("DOUBTFUL_TAIL")
});

fn has_word(s: &str) -> bool {
    s.chars().any(char::is_alphanumeric)
}
/// Nothing but remarks, for the text of a bracket.
fn only_noise(s: &str) -> bool {
    !has_word(&NOISE.replace_all(s, " "))
}
/// `s` without `re`, unless nothing would be left.
fn cut(s: &str, re: &Regex) -> Option<String> {
    let c = re.captures(s)?;
    let m = c.get(0)?;
    let rest =
        format!("{}{}{}", &s[..m.start()], c.name("cjk").map_or("", |x| x.as_str()), &s[m.end()..]);
    has_word(&rest).then_some(rest)
}
/// Removes what is certainly not part of a name. Remarks stand at the ends; anywhere else, the
/// words belong to it.
fn cut_noise(s: &str) -> String {
    let mut s = s.trim().to_string();
    while let Some(t) = [&*TAIL, &*TAIL_CJK, &*HEAD].iter().find_map(|r| cut(&s, r)) {
        s = t;
    }
    s.trim().to_string()
}

/// Puts a space between Latin and other letters, which regular expressions take for one word:
/// "live版".
fn spaced(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    let mut last: Option<char> = None;
    for c in s.chars() {
        if last.is_some_and(|l| {
            l.is_alphanumeric() && c.is_alphanumeric() && l.is_ascii() != c.is_ascii()
        }) {
            out.push(' ');
        }
        out.push(c);
        last = Some(c);
    }
    out
}
fn version_words() -> [(&'static Regex, Version); 16] {
    use Version::*;
    [
        (&LIVE, Live),
        (&REMIX, Remix),
        (&COVER, Cover),
        (&INST, Instrumental),
        (&ACOUSTIC, Acoustic),
        (&TV, TvSize),
        (&FAST, SpedUp),
        (&SLOW, Slowed),
        (&DEMO, Demo),
        (&MANDARIN, Mandarin),
        (&CANTONESE, Cantonese),
        (&TAIWANESE, Taiwanese),
        (&JAPANESE, Japanese),
        (&KOREAN, Korean),
        (&ENGLISH, English),
        (&REMAKE, Remake),
    ]
}
/// False for the "ライブ" in "ドライブ": kana and hangul have no spaces to tell words apart.
fn whole(s: &str, m: &regex::Match) -> bool {
    let kind = |c: Option<char>| c.map(class).filter(|k| matches!(k, Class::Kana | Class::Hangul));
    let first = kind(m.as_str().chars().next());
    first.is_none() || first != kind(s[..m.start()].chars().next_back())
}
/// Versions named in a remark, such as the text of a bracket.
fn versions(folded: &str) -> BTreeSet<Version> {
    let s = spaced(folded);
    version_words()
        .into_iter()
        .filter(|(r, _)| r.find_iter(&s).any(|m| whole(&s, &m)))
        .map(|x| x.1)
        .collect()
}
/// Whether a version word in the name itself speaks about the recording.
fn is_note(s: &str, m: &regex::Match) -> bool {
    let after = &s[m.end()..];
    let by = after.trim_start().starts_with("by ")
        && ["cover", "covered", "remix", "mashup"].contains(&m.as_str());
    whole(s, m)
        && (!VERSION_WORD.is_match(m.as_str())
            || m.start() > 0 && (by || VERSION_NOTE.is_match(after)))
}
fn versions_in_name(folded: &str) -> BTreeSet<Version> {
    let s = spaced(folded);
    version_words()
        .into_iter()
        .filter(|(r, _)| r.find_iter(&s).any(|m| is_note(&s, &m)))
        .map(|x| x.1)
        .collect()
}

/// A name in comparable form, with the original kept for working out how it sounds.
#[derive(Debug, Clone, PartialEq)]
pub struct Name {
    pub fold: String,
    raw: String,
    /// Ends in a word that may be a remark; the next name is without it.
    doubtful: bool,
}

impl Name {
    pub fn new(s: &str) -> Self {
        Self { fold: fold(s), raw: s.trim().to_string(), doubtful: false }
    }
    /// As written, without remarks.
    pub fn display(&self) -> &str {
        &self.raw
    }
    pub(crate) fn doubtful(&self) -> bool {
        self.doubtful
    }
}

/// A title split into the name itself and what is said about it.
#[derive(Debug, Clone)]
pub struct TitleKey {
    /// Names that may identify the song: main part first, then bracketed subtitles.
    pub names: Vec<Name>,
    pub versions: BTreeSet<Version>,
}

impl TitleKey {
    pub fn new(title: &str) -> Self {
        let cleaned = FEAT.replace_all(title, " ").into_owned();
        let main = BRACKET.replace_all(&cleaned, " ");
        let mut v = versions_in_name(&fold(&main));
        let mut names: Vec<Name> = Vec::new();
        let mut add = |s: &str| {
            let sure = cut_noise(s);
            let short = cut(&sure, &DOUBTFUL_TAIL);
            let doubtful = short.is_some();
            for (raw, doubtful) in [(Some(sure), doubtful), (short, false)] {
                let Some(raw) = raw else { continue };
                let f = strip_version_words(&fold(&raw));
                if !f.is_empty() && !names.iter().any(|n: &Name| n.fold == f) {
                    names.push(Name { fold: f, raw: raw.trim().to_string(), doubtful });
                }
            }
        };
        if !only_noise(&main) {
            add(&main);
        }
        if let Some((own, other)) = translated(&main) {
            add(&own);
            add(&other);
        }
        let split = main.replace(" - ", "|");
        for (i, part) in split.split(['–', '~', '/', '／', '|', '｜']).enumerate() {
            if i > 0 {
                v.extend(versions(&fold(part)));
            }
            if !only_noise(part) {
                add(part);
            }
        }
        for c in BRACKET.captures_iter(&cleaned) {
            let said = versions(&fold(&c[1]));
            if said.is_empty() && !only_noise(&c[1]) {
                add(&c[1]);
            }
            v.extend(said);
        }
        if names.is_empty() {
            names.push(Name::new(if has_word(&main) { &main } else { title }));
        }
        Self { names, versions: v }
    }
}

/// The two names in "楓Maple Leaf".
pub(crate) fn translated(title: &str) -> Option<(String, String)> {
    let title = cut_noise(&BRACKET.replace_all(title, " "));
    let c = TRANSLATED.captures(&title)?;
    let get = |a, b| c.get(a).or(c.get(b)).map(|m| m.as_str().trim().to_string());
    // "晴天 Official Video", "夜曲 Live Version"
    let (own, other) = (get(1, 3)?, get(2, 4)?);
    (!only_noise(&other) && versions(&fold(&other)).is_empty()).then_some((own, other))
}

fn strip_version_words(s: &str) -> String {
    let mut t = spaced(s);
    let mut any = false;
    for (r, _) in version_words() {
        let mut u = String::new();
        let mut at = 0;
        for m in r.find_iter(&t).filter(|m| is_note(&t, m)) {
            u.push_str(&t[at..m.start()]);
            u.push(' ');
            at = m.end();
        }
        u.push_str(&t[at..]);
        // A song may really be called "Live" or "Remix".
        if at > 0 && !u.trim().is_empty() {
            t = u;
            any = true;
        }
    }
    if !any {
        t = s.to_string();
    }
    let t = t.replace(" version", " ").replace(" ver ", " ");
    let t = t.trim_end();
    let t = [" ver", " 版", " ばーじょん"]
        .iter()
        .find_map(|x| t.strip_suffix(x).filter(|r| any && !r.trim().is_empty()))
        .or(t.strip_suffix(" ver"))
        .unwrap_or(t);
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Latin spelling of how a name sounds, for comparing 夜曲 with "Ye Qu" or さくら with "Sakura".
fn sound(s: &str, japanese: bool) -> String {
    let cs: Vec<char> = s.chars().collect();
    let has = |k: Class| cs.iter().any(|&c| class(c) == k);
    let r = if has(Class::Hangul) {
        readings::ko::romanize(&cs)
            .into_iter()
            .zip(&cs)
            .map(|(r, c)| r.unwrap_or_else(|| c.to_string()))
            .collect()
    } else if has(Class::Kana) || (japanese && has(Class::Han)) {
        let k = readings::ja::to_kana(s);
        readings::ja::romaji(&[&k]).concat()
    } else if has(Class::Han) {
        readings::zh::pinyin(&cs)
            .into_iter()
            .zip(&cs)
            .map(|(r, c)| r.map_or_else(|| c.to_string(), |p| readings::zh::toneless(&p)))
            .collect::<String>()
    } else {
        s.to_string()
    };
    let r: String = r
        .to_lowercase()
        .chars()
        .map(crate::text::strip_diacritic)
        .filter(char::is_ascii_alphanumeric)
        .collect();
    // toukyou / tokyo / tōkyō
    r.replace("ou", "o").replace("uu", "u").replace("oo", "o")
}

fn script(s: &str) -> (bool, bool) {
    let latin = s.chars().any(|c| class(c) == Class::Letter);
    let cjk = s.chars().any(|c| matches!(class(c), Class::Han | Class::Kana | Class::Hangul));
    (latin, cjk)
}

/// 0–1 similarity of two names, looking across scripts when they differ.
pub fn name_similarity(na: &Name, nb: &Name) -> f32 {
    let (a, b) = (na.fold.as_str(), nb.fold.as_str());
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let (x, y): (String, String) = (a.split_whitespace().collect(), b.split_whitespace().collect());
    if x == y {
        return 1.0;
    }
    let mut best = similarity(&x, &y);
    let (nx, ny) = (x.chars().count(), y.chars().count());
    let (short, long, ns, nl) = if nx <= ny { (&x, &y, nx, ny) } else { (&y, &x, ny, nx) };
    if long.contains(short.as_str()) && (ns >= 3 || (ns == 2 && !short.is_ascii())) {
        best = best.max(0.6 + 0.35 * ns as f32 / nl as f32);
    }
    let ((la, ca), (lb, cb)) = (script(a), script(b));
    if ca != cb && (la || lb) {
        for japanese in [false, true] {
            let (p, q) = (sound(&na.raw, japanese), sound(&nb.raw, japanese));
            if p.len() >= 3 && q.len() >= 3 {
                best = best.max(similarity(&p, &q) * 0.92);
            }
        }
    }
    best
}

pub fn title_similarity(query: &[TitleKey], cand: &TitleKey) -> f32 {
    let mut best = 0f32;
    for (qi, q) in query.iter().enumerate() {
        for (i, a) in q.names.iter().enumerate() {
            for (j, b) in cand.names.iter().enumerate() {
                // "光 Full" and "花 Full" have only the remark in common.
                if a.doubtful && b.doubtful && a.fold != b.fold {
                    continue;
                }
                let w = if i + j == 0 { 1.0 } else { 0.95 } * if qi == 0 { 1.0 } else { 0.98 };
                best = best.max(name_similarity(a, b) * w);
            }
        }
    }
    best
}

fn artists(s: &str) -> Vec<Name> {
    let s = ARTIST_FEAT.replace_all(s, " / $1");
    let mut v: Vec<Name> = s
        .split(['/', '&', ',', '、', '，', ';', '+', '×', '＆', '|', '(', ')', '（', '）', '・'])
        .map(Name::new)
        .filter(|x| !x.fold.is_empty())
        .collect();
    let whole = Name::new(&s);
    if !v.contains(&whole) {
        v.push(whole);
    }
    v
}

pub fn artist_similarity(query: &[String], cand: &str) -> f32 {
    let c = artists(cand);
    query
        .iter()
        .flat_map(|q| artists(q))
        .flat_map(|q| c.iter().map(move |x| name_similarity(&q, x)).collect::<Vec<_>>())
        .fold(0.0, f32::max)
}

fn duration_score(a: u32, b: u32) -> f32 {
    match a.abs_diff(b) {
        0..=2500 => 1.0,
        2501..=6000 => 0.8,
        6001..=12_000 => 0.45,
        12_001..=25_000 => 0.15,
        _ => 0.0,
    }
}

/// How well a recording of length `a` fits the song `b`. A shorter one may be a TV size or another
/// edit; which lines it has is found by listening, so its length says little against the song.
fn length_score(a: u32, b: u32, short: bool) -> f32 {
    let cut = if a >= b {
        0.0
    } else if short || a <= 150_000 {
        0.7
    } else {
        0.3
    };
    duration_score(a, b).max(cut)
}

/// Prepared query, reusable across candidates.
pub struct Ranker {
    titles: Vec<TitleKey>,
    versions: BTreeSet<Version>,
    artists: Vec<String>,
    duration_ms: Option<u32>,
}

impl Ranker {
    pub fn new(q: &SongQuery) -> Self {
        let titles: Vec<TitleKey> =
            std::iter::once(&q.title).chain(&q.title_aliases).map(|t| TitleKey::new(t)).collect();
        Self {
            versions: titles.first().map(|t| t.versions.clone()).unwrap_or_default(),
            titles,
            artists: q.artist.iter().chain(&q.artist_aliases).cloned().collect(),
            duration_ms: q.duration_ms,
        }
    }

    /// 0–1. Below about 0.5 the candidate is probably another song.
    pub fn score(
        &self,
        title: &str,
        extra_titles: &[String],
        artist: &str,
        duration_ms: Option<u32>,
    ) -> f32 {
        let key = TitleKey::new(title);
        let mut t = title_similarity(&self.titles, &key);
        for x in extra_titles {
            t = t.max(title_similarity(&self.titles, &TitleKey::new(x)) * 0.97);
        }
        let (mut sum, mut weight) = (t * 0.55, 0.55);
        if !self.artists.is_empty() && !artist.trim().is_empty() {
            sum += artist_similarity(&self.artists, artist) * 0.28;
            weight += 0.28;
        }
        if let (Some(a), Some(b)) = (self.duration_ms, duration_ms)
            && b > 0
        {
            sum += length_score(a, b, self.versions.contains(&Version::TvSize)) * 0.17;
            weight += 0.17;
        }
        let mut s = sum / weight;
        for v in self.versions.symmetric_difference(&key.versions) {
            s -= match v {
                // The full song has all lines of its TV size, but not the other way round, unless
                // it is as long.
                Version::TvSize
                    if self.versions.contains(v)
                        || self
                            .duration_ms
                            .zip(duration_ms)
                            .is_some_and(|(a, b)| duration_score(a, b) >= 0.8) =>
                {
                    0.0
                }
                Version::Instrumental => 0.35,
                Version::Remix | Version::TvSize | Version::SpedUp | Version::Slowed => 0.12,
                Version::Live | Version::Demo | Version::Acoustic => 0.08,
                // Other words, but the title is only a hint and the language is heard.
                Version::Mandarin
                | Version::Cantonese
                | Version::Taiwanese
                | Version::Japanese
                | Version::Korean
                | Version::English => 0.08,
                Version::Cover | Version::Remake => 0.04,
            };
        }
        // A perfect artist and duration cannot rescue another song of the same singer.
        if t < 0.45 {
            s = s.min(t);
        }
        s.clamp(0.0, 1.0)
    }

    pub fn score_candidate(&self, c: &LyricCandidate) -> f32 {
        self.score(&c.title, &[], &c.artist, c.duration_ms)
    }
}

pub(crate) fn query_from_video_title(title: &str, uploader: Option<&str>) -> SongQuery {
    let mut q = SongQuery::default();
    let mut guests = Vec::new();
    for c in FEAT.captures_iter(title) {
        guests.extend(c.get(1).or(c.get(2)).map(|m| m.as_str().trim().to_string()));
    }
    let t = FEAT.replace_all(title, " ").into_owned();
    // Brackets holding only noise go; the rest may be the title or a version note.
    let t = BRACKET
        .replace_all(
            &t,
            |c: &regex::Captures| {
                if only_noise(&c[1]) { " ".to_string() } else { c[0].to_string() }
            },
        )
        .into_owned();
    let tidy = |s: &str| {
        // A part between dashes may be nothing but a remark.
        let s = if only_noise(s) && TAIL.is_match(s) { String::new() } else { cut_noise(s) };
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .trim_matches(|c: char| c.is_whitespace() || "-–—|｜/／:：,，·、\"".contains(c))
            .to_string()
    };
    if let Some(c) = QUOTED.captures(&t) {
        q.title = tidy(&c[1]);
        let rest = tidy(&t.replace(&c[0], " "));
        let rest = tidy(&BRACKET.replace_all(&rest, " "));
        q.artist = (!rest.is_empty()).then_some(rest);
    } else {
        let parts: Vec<String> = t
            .replace(" - ", "|")
            .split(['–', '—', '|', '｜', '／'])
            .map(tidy)
            .filter(|s| !s.is_empty())
            .collect();
        match parts.as_slice() {
            [] => q.title = title.trim().to_string(),
            [one] => q.title.clone_from(one),
            [a, b, ..] => {
                // YouTube uploads mostly write "artist - title"; keep the other order as an alias.
                let up = Name::new(uploader.unwrap_or(""));
                let swap = name_similarity(&up, &Name::new(b))
                    > name_similarity(&up, &Name::new(a)).max(0.7);
                let (ar, ti) = if swap { (b, a) } else { (a, b) };
                q.title.clone_from(ti);
                q.artist = Some(ar.clone());
                q.title_aliases.push(ar.clone());
                q.artist_aliases.push(ti.clone());
            }
        }
    }
    if q.title.is_empty() {
        q.title = title.trim().to_string();
    }
    if q.artist.is_none() {
        q.artist = uploader.map(|u| tidy(u.trim_end_matches(" - Topic"))).filter(|u| !u.is_empty());
    } else if let Some(u) = uploader.map(tidy).filter(|u| !u.is_empty()) {
        q.artist_aliases.push(u);
    }
    q.artist_aliases.extend(guests);
    q
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rank(q: &SongQuery, t: &str, a: &str, d: u32) -> f32 {
        Ranker::new(q).score(t, &[], a, Some(d))
    }
    #[test]
    fn scripts_and_versions() {
        let q = SongQuery::new("遠方的燈火", "山谷樂團").duration(240_000);
        let same = rank(&q, "远方的灯火", "山谷乐团", 241_000);
        assert!(same > 0.97, "{same}");
        assert!(rank(&q, "远方的灯火 (Live)", "山谷乐团", 262_000) < same - 0.1);
        assert!(rank(&q, "远方的灯火 (伴奏)", "山谷乐团", 241_000) < 0.7);
        assert!(rank(&q, "近處的人", "山谷樂團", 240_000) < 0.45);
        assert!(rank(&q, "Yuan Fang De Deng Huo", "Someone", 240_000) > 0.55);
    }
    #[test]
    fn a_translation_behind_the_name() {
        let t = |s: &str| translated(s).map(|t| t.0);
        assert_eq!(
            [
                "燈Paper Lantern",
                "燈 Paper Lantern (Official Video)",
                "遠方Horizon",
                "LOVEの歌",
                "君とDance",
                "晴天 Official Video",
                "晴天 Live Version",
                "Paper Lantern",
                "晴天"
            ]
            .map(t),
            [
                Some("燈".into()),
                Some("燈".into()),
                Some("遠方".into()),
                None,
                None,
                None,
                None,
                None,
                None
            ]
        );
        let q = SongQuery::new("燈Paper Lantern", "山谷樂團").duration(240_000);
        assert!(
            rank(&q, "灯", "山谷乐团", 240_500) > 0.9
                && rank(&q, "近處的人", "山谷樂團", 240_000) < 0.45
        );
        assert!(crate::providers::phrases(&q).contains(&"燈 山谷樂團".to_string()));
    }
    #[test]
    fn readings_match() {
        assert!(name_similarity(&Name::new("さくら"), &Name::new("Sakura")) > 0.9);
        assert!(name_similarity(&Name::new("東京"), &Name::new("Tokyo")) > 0.85);
        assert!(name_similarity(&Name::new("바람"), &Name::new("Baram")) > 0.9);
        assert!(name_similarity(&Name::new("夜"), &Name::new("day")) < 0.4);
    }
    #[test]
    fn guests_do_not_hurt() {
        let q = SongQuery::new("Paper Boats", "Nora Vale");
        assert!(
            Ranker::new(&q).score("Paper Boats (feat. K. Lin)", &[], "Nora Vale / K. Lin", None)
                > 0.97
        );
    }
    #[test]
    fn video_titles() {
        let q = SongQuery::from_video_title(
            "山谷樂團 - 遠方的燈火 (Official Music Video) [4K]",
            Some("Valley Band"),
        );
        assert_eq!((q.title.as_str(), q.artist.as_deref()), ("遠方的燈火", Some("山谷樂團")));
        let q = SongQuery::from_video_title("【MV】小林一『夏の線路』", None);
        assert_eq!((q.title.as_str(), q.artist.as_deref()), ("夏の線路", Some("小林一")));
        let q = SongQuery::from_video_title("Paper Boats", Some("Nora Vale - Topic"));
        assert_eq!((q.title.as_str(), q.artist.as_deref()), ("Paper Boats", Some("Nora Vale")));
    }
    /// What two titles say about the version does not make them one song.
    #[test]
    fn versions_are_no_names() {
        for note in [
            "中文版",
            "粵語版",
            "Japanese Version",
            "2024 版",
            "Mara's Version",
            "Kestrel Remix",
            "Live at Rivergate",
            "TV Size",
        ] {
            let r = Ranker::new(
                &SongQuery::new(format!("紙船の歌 ({note})"), "Mara Quill").duration(200_000),
            );
            let other = r.score(&format!("遠い灯台 ({note})"), &[], "Mara Quill", Some(200_000));
            assert!(other < 0.45, "{note}: {other}");
            let (same, plain) = (
                r.score(&format!("紙船の歌 ({note})"), &[], "Mara Quill", Some(200_000)),
                r.score("紙船の歌", &[], "Mara Quill", Some(200_000)),
            );
            assert!(
                same >= 0.99 && plain >= 0.8 && (same > plain || note == "TV Size"),
                "{note}: {same} {plain}"
            );
        }
        let r = Ranker::new(&SongQuery::new("紙船 (粵語版)", "Mara Quill"));
        assert!(
            r.score("纸船 (粤语版)", &[], "Mara Quill", None)
                > r.score("纸船 (国语版)", &[], "Mara Quill", None) + 0.1
        );
    }

    /// Databases have the full song only. That a recording is shorter, or says so, is no reason
    /// against it.
    #[test]
    fn a_short_version_is_the_same_song() {
        for title in [
            "紙飛機の歌 (TV Size)",
            "紙飛機の歌 TV size ver.",
            "紙飛機の歌 (Short Ver.)",
            "紙飛機の歌",
        ] {
            let r = Ranker::new(&SongQuery::new(title, "Mara Quill").duration(90_000));
            let full = r.score("紙飛機の歌", &[], "Mara Quill", Some(245_000));
            assert!(full >= 0.9, "{title}: {full}");
            for (t, a, d) in [
                ("紙飛機の歌", "Other Band", 91_000),
                ("紙飛機", "Mara Quill", 90_000),
                ("紙飛機の歌 (Remix)", "Mara Quill", 90_000),
                ("紙飛機の歌 (Live)", "Mara Quill", 300_000),
                ("紙飛機の歌 (Instrumental)", "Mara Quill", 90_000),
                ("別の歌", "Mara Quill", 90_000),
            ] {
                assert!(r.score(t, &[], a, Some(d)) < full, "{title}: {t} {a}");
            }
            // An entry for just this version is still the best.
            assert!(r.score("紙飛機の歌 (TV Size)", &[], "Mara Quill", Some(89_500)) > full);
        }
        // Asked for the full song, a TV size entry lacks most of the words.
        let r = Ranker::new(&SongQuery::new("紙飛機の歌", "Mara Quill").duration(245_000));
        assert!(
            r.score("紙飛機の歌 (TV Size)", &[], "Mara Quill", Some(90_000))
                < r.score("紙飛機の歌", &[], "Mara Quill", Some(249_000)) - 0.1
        );
    }
    #[test]
    fn words_of_a_title_are_not_noise() {
        let first = |t: &str| crate::providers::phrases(&SongQuery::new(t, ""))[0].clone();
        for t in [
            "カラフル",
            "ビューティフル",
            "フルムーン",
            "Video Games",
            "Stereo Hearts",
            "Stay With Me",
            "Die With A Smile",
            "Full Moon",
            "With You",
            "插曲",
            "Live Forever",
            "Cover Me",
            "我的主題曲",
            "Half Full",
            "Make It Official",
        ] {
            assert_eq!(first(t), t);
        }
        let fit = |a: &str, b: &str| title_similarity(&[TitleKey::new(a)], &TitleKey::new(b));
        for (a, b) in [
            ("カラフル", "カラ"),
            ("フルムーン", "ムーン"),
            ("Video Games", "Games"),
            ("Stereo Hearts", "Hearts"),
            ("Stay With Me", "Stay"),
            ("Full Moon", "Moon"),
            ("Live Forever", "Forever"),
            ("Cover Me", "Me"),
            ("光 Full", "花 Full"),
        ] {
            assert!(fit(a, b) < 0.9, "{a} / {b}: {}", fit(a, b));
        }
        // What uploaders add is still left out.
        for (t, name) in [
            ("夜曲 Official Music Video", "夜曲"),
            ("夜曲 官方MV 高清", "夜曲"),
            ("夜曲歌词版", "夜曲"),
            ("Paper Boats (Official Video) [4K]", "Paper Boats"),
            ("MV 夜曲", "夜曲"),
            ("Paper Boats feat. K. Lin", "Paper Boats"),
            ("Paper Boats (with K. Lin)", "Paper Boats"),
            ("Paper Boats 2011 Remaster", "Paper Boats"),
            ("夜曲 MV", "夜曲"),
        ] {
            assert_eq!(first(t), name, "{t}");
            assert_eq!(fit(t, name), 1.0, "{t}");
        }
        // Words that may belong to the name or not: both are tried.
        for t in ["夜曲 Full", "夜曲 フル", "Paper Boats Audio", "Paper Boats Lyrics", "夜曲 插曲"]
        {
            let q = SongQuery::new(t, "山谷樂團");
            assert_eq!(crate::providers::phrases(&q)[0], format!("{t} 山谷樂團"));
            assert!(
                crate::providers::phrases(&q)
                    .iter()
                    .any(|p| t.starts_with(p.trim_end_matches(" 山谷樂團")) && !p.contains(t)),
                "{t}"
            );
            assert!(fit(t, t.rsplit_once(' ').unwrap().0) >= 0.9, "{t}");
        }
    }
    #[test]
    fn version_words_inside_a_name() {
        let v = |t: &str| TitleKey::new(t).versions.into_iter().collect::<Vec<_>>();
        for t in [
            "Live Forever",
            "Live and Let Die",
            "Cover Me",
            "Demo",
            "Karaoke Queen",
            "DJ Got Us",
            "We Live In Time",
            "ドライブ",
            "ディスカバー",
            "드라이브",
            "歌 (ドライブ)",
        ] {
            assert_eq!(v(t), [], "{t}")
        }
        for (t, x) in [
            ("Song (Live)", Version::Live),
            ("Song - Live at Wembley", Version::Live),
            ("Song Live 2019", Version::Live),
            ("Song Live", Version::Live),
            ("歌 现场版", Version::Live),
            ("Song Someone Remix", Version::Remix),
            ("Song Karaoke Version", Version::Instrumental),
            ("Song (Acoustic)", Version::Acoustic),
            ("Song cover by X", Version::Cover),
            ("歌 (Live版)", Version::Live),
        ] {
            assert_eq!(v(t), [x], "{t}")
        }
    }
    #[test]
    fn video_titles_keep_the_names() {
        let q =
            SongQuery::from_video_title("Official HIGE DANdism - Full Moon (Official Video)", None);
        assert_eq!(
            (q.title.as_str(), q.artist.as_deref()),
            ("Full Moon", Some("Official HIGE DANdism"))
        );
        let q = SongQuery::from_video_title("Nora Vale - Stay With Me", None);
        assert_eq!((q.title.as_str(), q.artist.as_deref()), ("Stay With Me", Some("Nora Vale")));
    }
}
