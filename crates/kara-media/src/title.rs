//! Guesses artist and song title from a video title such as `【MV】歌手「曲名」(Official Video) [4K]`.
//! Returns a confidence so callers can ask or search wider.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VersionFlags {
    pub live: bool,
    pub cover: bool,
    pub remix: bool,
    /// Karaoke, off vocal or instrumental: there is no lead vocal to separate.
    pub karaoke: bool,
    pub sped_up: bool,
    pub slowed: bool,
    pub nightcore: bool,
    pub acoustic: bool,
    /// TV size and other shortened versions.
    pub short: bool,
}

impl VersionFlags {
    /// Timing or key differs from the studio recording, so its timed lyrics will not fit as they
    /// are.
    pub fn differs_from_studio(self) -> bool {
        self.live
            || self.cover
            || self.remix
            || self.sped_up
            || self.slowed
            || self.nightcore
            || self.acoustic
            || self.short
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamePair {
    pub title: String,
    pub artist: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TitleGuess {
    pub title: String,
    /// Original artist. For covers this is empty unless the title names both.
    pub artist: Option<String>,
    pub featuring: Vec<String>,
    /// Who sings this cover, when stated.
    pub performer: Option<String>,
    pub flags: VersionFlags,
    /// 0–1. Below about 0.6 the alternatives are worth trying too.
    pub confidence: f32,
    pub alternatives: Vec<NamePair>,
}

macro_rules! re {
    ($name:ident, $re:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).expect("static pattern"));
    };
}

// Flag patterns. ASCII words need boundaries; CJK has none, so those match anywhere.
// "ドライブ" is not a "ライブ": words in kana and hangul must not go on to the left.
re!(
    LIVE,
    r"(?i)\blive\b|\bconcert\b|\btour\b|the first take|現場|现场|演唱會|演唱会|音樂會|音乐会|콘서트|(?P<p>^|[^\p{Katakana}ー])(?:ライブ|ライヴ)|(?P<q>^|[^\p{Hangul}])라이브"
);
re!(
    COVER,
    r"(?i)\bcover(?:ed)?\b|翻唱|翻自|歌ってみた|(?P<p>^|[^\p{Katakana}ー])カバー|(?P<q>^|[^\p{Hangul}])커버"
);
re!(REMIX, r"(?i)\bremix(?:ed)?\b|\bbootleg\b|\bmashup\b|リミックス|리믹스|混音|\bdj\s?版");
re!(
    KARAOKE,
    r"(?i)\bkaraoke\b|カラオケ|卡拉\s?ok|伴奏|伴唱|\boff[ -]?vocals?\b|\binstrumental\b|\binst\b\.?|\bktv\b|노래방|純音樂|纯音乐|\bminus one\b|消音|去人聲|去人声|無人聲|无人声|導唱|导唱|ガイドメロディ"
);
re!(SPED_UP, r"(?i)\bsped[ -]?up\b|\bspeed[ -]?up\b|加速版?|[\d.]*倍速");
re!(SLOWED, r"(?i)\bslowed\b(?:\s*(?:\+|and|&|n)?\s*reverb(?:ed)?)?|降速版?|慢速版?");
re!(NIGHTCORE, r"(?i)\bnightcore\b|ナイトコア");
re!(ACOUSTIC, r"(?i)\bacoustic\b|\bunplugged\b|アコースティック|不插電|不插电|어쿠스틱|彈唱|弹唱");
re!(
    SHORT,
    r"(?i)\btv[ -]?size\b|\btv ver\b\.?|\bshort ver(?:sion)?\b\.?|テレビサイズ|ワンコーラス|アニメサイズ"
);

// Words that say nothing about the song. A bracket made only of these is dropped.
re!(
    NOISE,
    concat!(
        r"(?i)\b(?:officials?|music|videos?|mv|m/v|pv|audio|lyrics?|visuali[sz]er|hd|hq|uhd|fhd|sd|[248]k|\d{2,3}\s?fps|\d{3,4}p|full|ver|version|high|quality|hi-?res|lossless|flac|\d{3}\s?kbps|",
        r"eng(?:lish)?|jpn|kor|chn|esp|romanized|romaji|romanization|pinyin|sub(?:s|bed|title[sd]?)?|vietsub|cc|colou?r coded|han|rom|with|teaser|trailer|performance|dance|practice|special|clip|remaster(?:ed)?|",
        r"explicit|clean|new|single|album|ep|original|song|premiere|studio|version|edition|digital|extended|karaoke|the|and|by|in|of|on screen|(?:19|20)\d{2}|wow|top|hits?|playlist|loop|1 hour|\d+ hours?)\b\.?|",
        r"官方|正式|完整|高音質|高音质|音質|音质|高清|高畫質|高画质|高画質|超清|藍光|蓝光|無損|无损|動態|动态|動画|歌詞|歌词|字幕|中字|中文|繁中|簡中|简中|繁體|繁体|簡體|简体|雙語|双语|中英|中日|中韓|日文|韓文|英文|羅馬|罗马|拼音|注音|首播|獨家|独家|音樂影片|音乐视频|影片|视频|音源|原版|原唱|修復|修复|重製|",
        r"付き|つき|公式|フル|ミュージック|ビデオ|リリック|가사|공식|뮤직비디오|자막|음원|발음|한글|해석|新歌|新曲|單曲|单曲|主打歌|主打|無廣告|无广告|純享|纯享|試聽|试听|推薦|推荐|經典|经典|熱門|热门|抖音|收藏|循環|循环|投稿|自製|自制|搬運|搬运|版|と|の"
    )
);

/// A film, series or game the song belongs to.
const WORK: &str = r"tvアニメ|アニメ|劇場版|ドラマ|映画|電影|电影|電視劇|电视剧|動畫|动画|動漫|动漫|韓劇|日劇|遊戲|游戏|드라마|영화|애니";
const ROLE: &str = r"主題歌|主題曲|主题曲|片頭曲|片头曲|片尾曲|插曲|挿入歌|推廣曲|推广曲|宣傳曲|宣传曲|オープニング(?:テーマ|主題歌)?|エンディング(?:テーマ|主題歌)?|テーマソング|テーマ曲|より|(?:original\s+)?soundtrack|ost(?:\s*part\.?\s*\d+)?|(?:ノンクレジット|ノンテロップ)?(?:op|ed)\s*\d*";
static TIE_UP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"(?i)^(?:.*(?:{WORK}).*|.*(?:主題歌|主題曲|主题曲|片頭曲|片头曲|片尾曲|插曲|挿入歌).*|.*\bost\b.*|.*(?:ノンクレジット|ノンテロップ).*|(?:creditless|clean)\s+(?:op|ed|opening|ending)\b.*|\b(?:op|ed)\s*\d*)$")).expect("static pattern")
});
static WORK_END: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"(?i)(?:{WORK})\s*$")).expect("static pattern"));
static ROLE_START: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"(?i)^\s*(?:的)?\s*(?:{ROLE})(?:\s|$|[^\w])?\s*")).expect("static pattern")
});

// Noise phrases safe to cut from the end of plain text.
re!(
    TAIL,
    concat!(
        r"(?i)(?:^|[\s,:|~・-]+|(?P<cjk>))(?:(?:the\s+)?official(?:\s+(?:music|lyrics?|audio|live|performance|animated|hd|4k))*(?:\s+(?:video|mv|m/v|pv|audio|clip|visuali[sz]er|teaser))?|",
        r"(?:music|lyrics?|performance|animated)\s+video|(?:full\s+)?(?:mv|m/v|pv)(?:\s+full)?|visuali[sz]er|(?:with\s+)?lyrics|(?:eng(?:lish)?|han|rom|jpn|kor|viet)(?:\s*[/|+]\s*\w{2,4})*\s*sub(?:s|bed|title[sd]?)?|vietsub|",
        r"hd|hq|uhd|[48]k|\d{3,4}p|full\s+ver(?:sion)?\.?|hi-?res|",
        r"(?:官方|正式|完整|高音質|高音质|高清|超清|無損|无损|動態|动态|中文|繁中|簡中|简中|中英|中日|雙語|双语|公式|日文|韓文)*(?:歌詞版|歌词版|動態歌詞|动态歌词|歌詞付き|歌詞|歌词|字幕|中字|完整版|高清版|官方版|官方\s*(?:mv|m/v)|mv|音樂影片|音乐视频|首播|音質|音质|가사|뮤직비디오|ミュージックビデオ|リリックビデオ))\s*$"
    )
);
// "Full" at the end of a title in another script, where it cannot be part of the name.
re!(
    WHOLE_TAIL,
    r"(?i)[\s\-|~・]*(?:\bfull(?:\s*(?:size|chorus|song|audio|video|length))?|フル(?:サイズ|コーラス|バージョン|尺)|完整音源|全曲|풀\s?버전)\s*$|[\s\-|~・]+フル\s*$"
);
// The same after a Latin title, where a lone "Full" may belong to it.
re!(WHOLE_LATIN, r"(?i)[\s\-|~]+full\s+(?:size|song|audio|video|length)\s*$");
re!(HEAD, r"(?i)^\s*(?:official\s+)?(?:mv|m/v|pv)(?:\s*[-:|]\s*|\s+)");
re!(
    FEAT,
    r"(?i)[\s,]*\b(?:feat|ft|featuring)\b\.?\s*(?P<who>[^()\[\]【】「」『』《》|/]+?)(?P<end>\s+-\s|\s*$)"
);
re!(COVERED_BY, r"(?i)[\s\-/|]*\b(?:covered|cover|sung)\s+by\b[\s.:]*(?P<who>.+)$");
re!(
    LIVE_TAIL,
    r"(?:\s+LIVE|(?i:\s+live\s+(?:at|from)\s.+|\s+live\s+(?:ver(?:sion)?\.?|版|session|performance|clip)|\s*(?:live|現場|现场|演唱會|演唱会|ライブ|라이브)(?:版|ver\.?|映像|클립)))\s*$"
);
re!(
    COVER_TAIL,
    r"(?i)\s*(?:\bcover(?:\s+ver(?:sion)?\.?)?|翻唱版?|を?歌ってみた)\s*$|\s+(?:커버|カバー)\s*$"
);
re!(
    KARAOKE_EDGE,
    r"(?i)^\s*(?:karaoke|カラオケ|伴奏|卡拉\s?ok|ktv|노래방)\b?[\s:：-]*|[\s-]*(?:\bkaraoke(?:\s+ver(?:sion)?\.?)?|カラオケ|純?伴奏版?|卡拉\s?ok版?|\bktv(?:版)?|노래방|\boff[ -]?vocals?(?:\s+ver(?:sion)?\.?)?|\binstrumental(?:\s+ver(?:sion)?\.?)?|\binst\b\.?|導唱版?|导唱版?)\s*$"
);
re!(
    SPEED_TAIL,
    r"(?i)[\s-]*(?:\bsped[ -]?up(?:\s+ver(?:sion)?\.?)?|\bspeed[ -]?up(?:\s+ver(?:sion)?\.?)?|\bslowed(?:\s*(?:\+|and|&|n)?\s*reverb(?:ed)?)?|加速版|降速版|\bnightcore)\s*$|^\s*nightcore\s*[-:|]?\s*"
);
// Versions without a flag: a remake, another language, several songs in one.
re!(
    OTHER_VERSION,
    concat!(
        r"(?i)\b\p{L}[\p{L}.]*(?: \p{L}[\p{L}.]*)?'s ver(?:sion)?\b\.?|\b(?:19|20)\d{2}\s*(?:ver(?:sion)?\b\.?|版|重製版?|重制版?)|",
        r"(?:國語|国语|華語|华语|粵語|粤语|廣東話|日語|日语|日文|中文|英文|英語|英语|韓語|韩语|韓文|韩文|台語|閩南語|闽南语|日本語|韓国語|中国語|한국어|일본어|영어|중국어)\s*(?:版|ver(?:sion)?\b\.?|バージョン|버전)|",
        r"\b(?:japanese|english|korean|chinese|mandarin|cantonese|taiwanese|spanish|french|german)\s+ver(?:sion)?\b\.?|\bre-?recorded\b|\bdemo\b|\b(?:piano|guitar|orchestral?|rock|jazz|radio|stripped)\s+(?:ver(?:sion)?\b\.?|edit\b)|",
        r"(?:鋼琴|钢琴|吉他|搖滾|摇滚)版|弾き語り|\ba ?cappella\b|\bmedley\b|メドレー|串燒|串烧|組曲|메들리|\bthe first take\b"
    )
);
// Said next to a version, but not part of it.
re!(
    BESIDE,
    r"(?i)\b(?:official|music|lyrics?|video|audio|visuali[sz]er|m/?v|hd|hq|[48]k|with)\b\.?|官方|高清|字幕|歌詞|歌词|動態|动态"
);
re!(HASHTAG, r"(?:^|\s)#[^\s#]+");
re!(NAMES, r"(?i)\s*(?:,|、|，|&|＆|\band\b|×|\sx\s|\+|/)\s*");
re!(BAR, r"\s*[|｜]\s*");
re!(DASH, r"\s+[-–—―]+\s*|\s*[-–—―]+\s+");
re!(SLASH, r"\s+/\s*|\s*/\s+");
re!(BY, r"(?i)^(?P<t>.+?)\s+by\s+(?P<a>.+)$");
re!(
    UPLOADER_TAIL,
    r"(?i)(?:\s*[-|]?\s*(?:\bofficial\b|\byoutube\b|\bchannel\b|\bvevo\b|(?-i:VEVO)|官方專屬頻道|官方频道|官方頻道|官方账号|官方|頻道|频道|公式チャンネル|公式|チャンネル|공식채널|공식))+\s*$"
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    /// 「」『』《》“” and spaced '…': normally the song title.
    Quote,
    /// ( ) and { }
    Round,
    /// 【 】 and [ ]
    Square,
}

#[derive(Debug, Clone)]
struct Piece {
    kind: Kind,
    text: String,
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF)
}

/// Full-width letters, digits and separators to ASCII; invisible characters and emoji removed.
fn normalise(raw: &str) -> String {
    let mapped: String = raw
        .chars()
        .filter_map(|c| match c {
            '\u{3000}' | '\u{a0}' | '\t' | '\n' | '\r' => Some(' '),
            '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2069}'
            | '\u{feff}'
            | '\u{fe0e}'
            | '\u{fe0f}' => None,
            '\u{1f000}'..='\u{1faff}' | '\u{2600}'..='\u{27bf}' | '\u{2b00}'..='\u{2bff}' => {
                Some(' ')
            }
            '０'..='９'
            | 'Ａ'..='Ｚ'
            | 'ａ'..='ｚ'
            | '（'
            | '）'
            | '［'
            | '］'
            | '｛'
            | '｝'
            | '｜'
            | '／'
            | '－'
            | '：'
            | '＆'
            | '＋'
            | '＃'
            | '＇'
            | '．' => char::from_u32(c as u32 - 0xFEE0),
            '〔' | '〖' => Some('【'),
            '〕' | '〗' => Some('】'),
            '〈' | '<' => Some('《'),
            '〉' | '>' => Some('》'),
            '’' => Some('\''),
            c => Some(c),
        })
        .collect();
    let no_tags = HASHTAG.replace_all(&mapped, " ").into_owned();
    if no_tags.trim().is_empty() { mapped.replace('#', " ") } else { no_tags }
}

fn closing(c: char) -> Option<(char, Kind)> {
    Some(match c {
        '「' => ('」', Kind::Quote),
        '『' => ('』', Kind::Quote),
        '《' => ('》', Kind::Quote),
        '“' => ('”', Kind::Quote),
        '(' => (')', Kind::Round),
        '{' => ('}', Kind::Round),
        '[' => (']', Kind::Square),
        '【' => ('】', Kind::Square),
        _ => return None,
    })
}

fn split_pieces(s: &str) -> Vec<Piece> {
    let chars: Vec<char> = s.chars().collect();
    let mut out: Vec<Piece> = Vec::new();
    let mut text = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let end = if let Some((close, kind)) = closing(c) {
            let mut depth = 0;
            chars[i..]
                .iter()
                .position(|&x| {
                    if x == c {
                        depth += 1;
                    } else if x == close {
                        depth -= 1;
                    }
                    depth == 0
                })
                .map(|n| (i + n, kind))
        } else if matches!(c, '\'' | '"' | '‘')
            && (i == 0 || chars[i - 1] == ' ' || (c == '"' && is_cjk(chars[i - 1])))
        {
            // 'Title' in Korean releases; the closing mark must end a word so that apostrophes
            // survive.
            let close = if c == '‘' { '\'' } else { c };
            (i + 2..chars.len())
                .find(|&j| {
                    chars[j] == close
                        && chars
                            .get(j + 1)
                            .is_none_or(|n| matches!(n, ' ' | '(' | '[' | '【') || is_cjk(*n))
                })
                .map(|j| (j, Kind::Quote))
        } else {
            None
        };
        if let Some((end, kind)) = end {
            if !text.trim().is_empty() {
                out.push(Piece { kind: Kind::Text, text: std::mem::take(&mut text) });
            }
            text.clear();
            out.push(Piece {
                kind,
                text: chars[i + 1..end].iter().collect::<String>().trim().to_owned(),
            });
            i = end + 1;
        } else {
            text.push(c);
            i += 1;
        }
    }
    if !text.trim().is_empty() {
        out.push(Piece { kind: Kind::Text, text });
    }
    out
}

fn has_word(s: &str) -> bool {
    s.chars().any(char::is_alphanumeric)
}

fn squeeze(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s.trim_matches(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '-' | '–'
                    | '—'
                    | '|'
                    | '/'
                    | ':'
                    | ','
                    | '、'
                    | '・'
                    | '•'
                    | '_'
                    | '】'
                    | ']'
                    | '【'
                    | '['
                    | '*'
                    | '='
            )
    })
    .to_owned()
}

/// Comparison key: lowercase letters and digits only.
fn key(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn same_name(a: &str, b: &str) -> bool {
    let (a, b) = (key(a), key(b));
    let (short, long) = if a.len() <= b.len() { (&a, &b) } else { (&b, &a) };
    let enough =
        if short.chars().any(is_cjk) { short.chars().count() >= 2 } else { short.len() >= 3 };
    !short.is_empty() && (short == long || (enough && long.contains(short.as_str())))
}

/// Puts a space between CJK and other letters, because the regex engine sees "歌詞Lyrics" as one
/// word.
fn spaced(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    let mut prev: Option<char> = None;
    for c in s.chars() {
        if prev
            .is_some_and(|p| p.is_alphanumeric() && c.is_alphanumeric() && is_cjk(p) != is_cjk(c))
        {
            out.push(' ');
        }
        out.push(c);
        prev = Some(c);
    }
    out
}

/// "Live", "Nightcore" or "off vocal ver." and nothing else.
fn only_flags(s: &str) -> bool {
    let all = [&LIVE, &COVER, &REMIX, &KARAOKE, &SPED_UP, &SLOWED, &NIGHTCORE, &ACOUSTIC, &SHORT];
    let s = spaced(s);
    all.iter().any(|re| re.is_match(&s))
        && is_noise(&all.iter().fold(s, |s, re| re.replace_all(&s, "$p$q ").into_owned()))
}

fn flags_in(s: &str, f: &mut VersionFlags) -> bool {
    let s = &spaced(s);
    let mut any = false;
    for (re, slot) in [
        (&LIVE, &mut f.live),
        (&COVER, &mut f.cover),
        (&REMIX, &mut f.remix),
        (&KARAOKE, &mut f.karaoke),
        (&SPED_UP, &mut f.sped_up),
        (&SLOWED, &mut f.slowed),
        (&NIGHTCORE, &mut f.nightcore),
        (&ACOUSTIC, &mut f.acoustic),
        (&SHORT, &mut f.short),
    ] {
        if re.is_match(s) {
            *slot = true;
            any = true;
        }
    }
    any
}

fn is_noise(s: &str) -> bool {
    !has_word(&NOISE.replace_all(&spaced(s), " "))
}

fn small(w: &str) -> bool {
    matches!(w.to_lowercase().as_str(), "the" | "and" | "by" | "in" | "of" | "with" | "new")
}
fn sure(w: &str) -> bool {
    w.chars().any(is_cjk)
        || matches!(
            w.to_lowercase().as_str(),
            "mv" | "m/v" | "pv" | "hd" | "hq" | "4k" | "8k" | "lyrics" | "vietsub" | "flac"
        )
}
fn ordinary(w: &str) -> bool {
    matches!(
        w.to_lowercase().as_str(),
        "music"
            | "song"
            | "top"
            | "hit"
            | "hits"
            | "dance"
            | "special"
            | "single"
            | "album"
            | "high"
            | "quality"
            | "clean"
            | "explicit"
            | "original"
            | "loop"
            | "wow"
            | "practice"
            | "extended"
            | "digital"
            | "edition"
            | "version"
            | "clip"
    )
}
/// Whether `s` is a remark and nothing else. [`is_noise`] also takes "Special" and "Music" for one.
fn only_remark(s: &str) -> bool {
    is_noise(s)
        && (TAIL.find(s).is_some_and(|m| m.start() == 0)
            || WHOLE_TAIL.find(s).is_some_and(|m| m.start() == 0)
            || spaced(s).split_whitespace().any(sure))
}

/// A title as words to search for: remarks such as "Lyrics", "官方" and "4K" are left out, everything
/// else stays in its place. For a search that knows nothing better.
pub fn search_text(raw: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    for p in split_pieces(&normalise(raw)) {
        if p.kind != Kind::Text && (is_noise(&p.text) || only_flags(&p.text)) {
            continue;
        }
        let text = KARAOKE.replace_all(&spaced(&p.text), " ").into_owned();
        let all: Vec<String> =
            text.split_whitespace().map(squeeze).filter(|w| has_word(w)).collect();
        let mut i = 0;
        while i < all.len() {
            let run = all[i..].iter().take_while(|w| !small(w) && is_noise(w)).count();
            // "Video Games" and "Good Song" are names: a single word is a remark only if it is
            // never anything else, or stands at the end and is not an ordinary word.
            let remark = run > 1
                || (run == 1 && (sure(&all[i]) || (i + 1 == all.len() && !ordinary(&all[i]))));
            if !remark {
                words.push(all[i].clone());
            }
            i += if remark { run } else { 1 };
        }
    }
    words.join(" ")
}

fn split_names(s: &str) -> Vec<String> {
    NAMES.split(s).map(squeeze).filter(|n| has_word(n)).collect()
}

#[derive(Default)]
struct Found {
    flags: VersionFlags,
    featuring: Vec<String>,
    performer: Option<String>,
}

impl Found {
    /// Reads a bracket. Returns its text when it may be a name rather than a remark.
    fn bracket(&mut self, s: &str) -> Option<String> {
        if !has_word(s) {
            return None;
        }
        let padded = format!(" {s}");
        if let Some(c) = COVERED_BY.captures(&padded) {
            self.flags.cover = true;
            self.performer.get_or_insert_with(|| squeeze(&c["who"]));
            return None;
        }
        if let Some(c) = FEAT.captures(&padded).filter(|c| c.get(0).is_some_and(|m| m.start() <= 1))
        {
            self.featuring.extend(split_names(&c["who"]));
            return None;
        }
        let lower = s.to_ascii_lowercase();
        if let Some(who) = lower.strip_prefix("with ").filter(|w| !is_noise(w)) {
            self.featuring.extend(split_names(&s[s.len() - who.len()..]));
            return None;
        }
        if flags_in(s, &mut self.flags) || is_noise(s) || TIE_UP.is_match(s) {
            return None;
        }
        Some(squeeze(s))
    }

    /// Removes remarks from plain text and records what they said.
    fn text(&mut self, s: &str) -> String {
        let mut s = s.to_owned();
        if let Some(c) = COVERED_BY.captures(&s) {
            self.flags.cover = true;
            self.performer.get_or_insert_with(|| squeeze(&c["who"]));
            let at = c.get(0).map_or(s.len(), |m| m.start());
            s.truncate(at);
        }
        if let Some(c) = FEAT.captures(&s) {
            self.featuring.extend(split_names(&c["who"]));
            let whole = c.get(0).map_or(0..0, |m| m.range());
            let keep = c["end"].to_owned();
            s.replace_range(whole, &keep);
        }
        loop {
            let before = s.clone();
            for (re, mark) in [
                (&*TAIL, None),
                (&*HEAD, None),
                (&*LIVE_TAIL, Some(0)),
                (&*COVER_TAIL, Some(1)),
                (&*KARAOKE_EDGE, Some(2)),
                (&*SPEED_TAIL, Some(3)),
            ] {
                let Some(m) = re.find(&s) else { continue };
                // "Under Cover" and similar are titles.
                if mark == Some(1)
                    && s[..m.start()].to_ascii_lowercase().trim_end().ends_with("under")
                {
                    continue;
                }
                let rest = format!("{}{}", &s[..m.start()], &s[m.end()..]);
                if !has_word(&rest) {
                    // The whole text is a remark; the caller decides whether to keep it.
                    continue;
                }
                match mark {
                    Some(0) => self.flags.live = true,
                    Some(1) => self.flags.cover = true,
                    Some(2) => self.flags.karaoke = true,
                    Some(3) => {
                        flags_in(m.as_str(), &mut self.flags);
                    }
                    _ => {}
                }
                s = rest;
            }
            for re in [&*WHOLE_TAIL, &*WHOLE_LATIN] {
                if let Some(m) = re.find(&s) {
                    let rest = s[..m.start()].trim_end();
                    if has_word(rest)
                        && (std::ptr::eq(re, &*WHOLE_LATIN)
                            || rest.chars().rev().find(|c| c.is_alphanumeric()).is_some_and(is_cjk))
                    {
                        s = rest.to_owned();
                    }
                }
            }
            if s == before {
                break;
            }
        }
        if REMIX.is_match(&s) {
            self.flags.remix = true;
        }
        squeeze(&s)
    }
}

/// Channel name without "Official", "- Topic", "VEVO" and the like, plus how sure it is the artist
/// (0–1).
fn channel_artist(uploader: &str) -> Option<(String, f32)> {
    let u = normalise(uploader);
    let u = u.trim();
    if let Some(a) = u.strip_suffix(" - Topic") {
        return Some((a.trim().to_owned(), 0.97));
    }
    if let Some(a) = u.strip_suffix("VEVO").filter(|a| has_word(a)) {
        // "ExampleArtistVEVO" → "Example Artist"
        let mut out = String::new();
        let mut prev_lower = false;
        for c in a.trim().chars() {
            if c.is_uppercase() && prev_lower {
                out.push(' ');
            }
            prev_lower = c.is_lowercase();
            out.push(c);
        }
        return Some((out, 0.9));
    }
    let cut = squeeze(&UPLOADER_TAIL.replace(u, ""));
    if !has_word(&cut) {
        return None;
    }
    let official = cut.len() < u.len();
    Some((cut, if official { 0.75 } else { 0.0 }))
}

/// "A-B" without spaces counts as a separator only next to CJK text, so "Ne-Yo" and "AC/DC" stay
/// whole.
fn split_tight(s: &str, sep: char) -> Option<(String, String)> {
    let chars: Vec<char> = s.chars().collect();
    let i = (1..chars.len().saturating_sub(1))
        .find(|&i| chars[i] == sep && (is_cjk(chars[i - 1]) || is_cjk(chars[i + 1])))?;
    Some((chars[..i].iter().collect(), chars[i + 1..].iter().collect()))
}

#[derive(Clone, Copy, PartialEq)]
enum Sep {
    Dash,
    Slash,
    Bar,
}

fn split_segments(s: &str) -> (Vec<String>, Sep) {
    let parts = |re: &Regex, s: &str| {
        re.split(s).map(str::to_owned).filter(|p| has_word(p)).collect::<Vec<_>>()
    };
    let bars = parts(&BAR, s);
    // "Artist - Title | Series | Label": the part with the dash is the song.
    let main =
        if bars.len() > 1 { bars.iter().find(|b| parts(&DASH, b).len() > 1) } else { bars.first() };
    let Some(main) = main else { return (bars, Sep::Bar) };
    let mut dash = parts(&DASH, main);
    if dash.len() > 1 {
        // "Artist - Title / Series"
        if let Some(last) = dash.pop() {
            dash.extend(parts(&SLASH, &last));
        }
        return (dash, Sep::Dash);
    }
    let slash = parts(&SLASH, main);
    if slash.len() > 1 {
        return (slash, Sep::Slash);
    }
    if let Some((a, b)) = split_tight(main, '-') {
        return (vec![a, b], Sep::Dash);
    }
    if let Some((a, b)) = split_tight(main, '/') {
        return (vec![a, b], Sep::Slash);
    }
    (vec![main.clone()], Sep::Dash)
}

/// Which versions a title names, as it is written there: "Live at Rivergate", "TV Size", "粵語版". Not
/// "Full" or "Official Video", and not words of a name such as "Live Forever".
pub fn version_remarks(raw: &str) -> Vec<String> {
    let pieces = split_pieces(&normalise(raw));
    let all = key(&pieces.iter().map(|p| p.text.as_str()).collect::<String>());
    let named = |s: &str| {
        let s = spaced(s);
        flags_in(&s, &mut VersionFlags::default()) || OTHER_VERSION.is_match(&s)
    };
    let mut out: Vec<String> = Vec::new();
    let mut add = |s: &str| {
        let text = squeeze(&BESIDE.replace_all(s, " "));
        let text = if !has_word(&text) || !named(&text) { squeeze(s) } else { text };
        let k = key(&text);
        if k.is_empty() || text.chars().count() > 40 || out.iter().any(|o| key(o).contains(&k)) {
            return;
        }
        out.retain(|o| !k.contains(&key(o)));
        out.push(text);
    };
    for p in &pieces {
        match p.kind {
            Kind::Quote => {}
            Kind::Round | Kind::Square => {
                if named(&p.text) && key(&p.text) != all {
                    add(&p.text)
                }
            }
            Kind::Text => {
                for part in BAR.split(&p.text).flat_map(|b| split_segments(b).0) {
                    let whole = |s: &str| {
                        let s = spaced(s);
                        only_flags(&s)
                            || OTHER_VERSION.find(&s).is_some_and(|m| {
                                !has_word(&s[..m.start()]) && !has_word(&s[m.end()..])
                            })
                    };
                    if whole(&part) {
                        if key(&part) != all {
                            add(&part)
                        }
                        continue;
                    }
                    let mut s = squeeze(&part);
                    loop {
                        let mut ends: Vec<(std::ops::Range<usize>, bool)> = [
                            &TAIL,
                            &LIVE_TAIL,
                            &COVER_TAIL,
                            &KARAOKE_EDGE,
                            &SPEED_TAIL,
                            &COVERED_BY,
                        ]
                        .iter()
                        .enumerate()
                        .filter_map(|(i, re)| Some((re.find(&s)?.range(), i > 0)))
                        .collect();
                        ends.extend(
                            [&SHORT, &ACOUSTIC, &REMIX, &OTHER_VERSION]
                                .iter()
                                .filter_map(|re| re.find_iter(&s).last())
                                .filter(|m| !has_word(&s[m.end()..]))
                                .map(|m| (m.range(), true)),
                        );
                        // "Under Cover" is a name.
                        let end = ends.into_iter().find(|(r, _)| {
                            has_word(&s[r.clone()])
                                && (has_word(&s[..r.start]) || has_word(&s[r.end..]))
                                && !s[..r.start].trim_end().to_ascii_lowercase().ends_with("under")
                        });
                        let Some((r, says)) = end else { break };
                        if says {
                            add(&s[r.clone()])
                        }
                        s = squeeze(&format!("{} {}", &s[..r.start], &s[r.end..]));
                    }
                }
            }
        }
    }
    out
}

/// `title` with the versions that `raw` names, unless it has them: `Paper Lanterns (TV Size)`. A
/// title alone would not tell why this recording differs from the one that everybody knows.
pub fn with_version(title: &str, raw: &str) -> String {
    let mut out = title.trim().to_string();
    if out.is_empty() {
        return out;
    }
    let have = version_remarks(title);
    let end = key(title);
    for r in version_remarks(raw).into_iter().take(2) {
        let k = key(&r);
        if !end.ends_with(&k)
            && !have.iter().any(|h| {
                let h = key(h);
                h.contains(&k) || k.contains(&h)
            })
        {
            out.push_str(&format!(" ({r})"))
        }
    }
    out
}

/// Splits a video title into song title and artist. `uploader` is the channel name if known.
pub fn parse_title(raw: &str, uploader: Option<&str>) -> TitleGuess {
    let channel = uploader.and_then(channel_artist);
    let is_channel = |s: &str| channel.as_ref().is_some_and(|(c, _)| same_name(c, s));
    let mut found = Found::default();
    let mut pieces = split_pieces(&normalise(raw));

    // Drop the "work" in "アニメ「work」主題歌", keep "song".
    let mut i = 0;
    while i < pieces.len() {
        if pieces[i].kind == Kind::Quote {
            let role_after = pieces
                .get(i + 1)
                .filter(|p| p.kind == Kind::Text)
                .and_then(|p| ROLE_START.find(&p.text).map(|m| m.end()));
            let work_before =
                i > 0 && pieces[i - 1].kind == Kind::Text && WORK_END.is_match(&pieces[i - 1].text);
            let others = pieces.iter().enumerate().any(|(j, p)| {
                j != i
                    && p.kind != Kind::Round
                    && has_word(&p.text)
                    && !is_noise(&p.text)
                    && !(work_before
                        && j == i - 1
                        && WORK_END.replace(&p.text, "").trim().is_empty())
            });
            if (role_after.is_some() || work_before) && others {
                if let Some(end) = role_after {
                    pieces[i + 1].text.replace_range(..end, " ");
                }
                if work_before {
                    pieces[i - 1].text = WORK_END.replace(&pieces[i - 1].text, " ").into_owned();
                }
                pieces.remove(i);
                continue;
            }
        }
        i += 1;
    }

    // Read brackets; what is left are texts, quotes and brackets that may hold a name.
    let mut kept: Vec<Piece> = Vec::new();
    let mut translations = Vec::new();
    // Whether something else already looks like the name.
    let named = pieces.iter().any(|p| {
        (p.kind == Kind::Quote && has_word(&p.text) && !is_noise(&p.text))
            || (p.kind == Kind::Text && DASH.is_match(&p.text))
    });
    for p in pieces {
        match p.kind {
            Kind::Text => kept.push(p),
            Kind::Round => translations.extend(found.bracket(&p.text)),
            Kind::Square => {
                kept.extend(found.bracket(&p.text).map(|text| Piece { kind: Kind::Square, text }))
            }
            Kind::Quote
                if p.text.chars().count() > 1
                    && (only_remark(&p.text) || (named && is_noise(&p.text))) => {}
            Kind::Quote => kept.push(p),
        }
    }

    let texts = |from: &[Piece]| {
        from.iter()
            .filter(|p| p.kind == Kind::Text)
            .map(|p| p.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut artist: Option<String> = None;
    let mut alternatives: Vec<NamePair> = Vec::new();
    let title: String;
    let mut confidence: f32;

    let quote = kept.iter().position(|p| p.kind == Kind::Quote && has_word(&p.text));
    let square = kept.iter().position(|p| p.kind == Kind::Square);
    let all_text = texts(&kept);
    let topic = channel.as_ref().is_some_and(|(_, c)| *c > 0.95);

    if topic {
        // Auto-generated channels carry the exact song title.
        title = found.text(&all_text);
        confidence = 0.95;
    } else if let Some(q) = quote {
        let before = found.text(&texts(&kept[..q]));
        let after = found.text(&texts(&kept[q + 1..]));
        let useful = |s: &String| has_word(s) && !is_noise(s) && !TIE_UP.is_match(s);
        let first_of = |s: String| {
            split_segments(&s)
                .0
                .into_iter()
                .map(|p| squeeze(&p))
                .find(|p| has_word(p) && !is_noise(p))
        };
        let lentic = square.filter(|&s| s < q).map(|s| kept[s].text.clone());
        title = squeeze(&kept[q].text);
        if useful(&before) {
            artist = first_of(before);
            confidence = 0.88;
        } else if let Some(l) = lentic {
            artist = Some(l);
            confidence = 0.8;
        } else if useful(&after) {
            artist = first_of(after);
            confidence = 0.7;
        } else {
            confidence = 0.5;
        }
        if artist.as_deref().is_some_and(is_channel) {
            confidence = 0.96;
        }
    } else {
        let (raw_parts, sep) = split_segments(&all_text);
        let had = raw_parts.len();
        let parts: Vec<String> = raw_parts
            .iter()
            .map(|p| found.text(p))
            .filter(|p| {
                // "Artist - Title - Live" and "… | Official MV"
                if had == 1 {
                    return has_word(p);
                }
                // "Artist - Special": of two parts, the second is the name unless it is surely
                // none.
                let noise = if had == 2 { only_remark(p) } else { is_noise(p) };
                let remark = noise
                    || TIE_UP.is_match(p)
                    || only_flags(p)
                    || (flags_in(p, &mut VersionFlags::default())
                        && p.split_whitespace().count() <= 3
                        && had > 2);
                has_word(p) && !remark
            })
            .collect();
        if had > 1 {
            for p in raw_parts
                .iter()
                .map(|p| squeeze(p))
                .filter(|p| !parts.contains(p) && p.split_whitespace().count() <= 3)
            {
                flags_in(&p, &mut found.flags);
            }
        }
        let square = square.map(|s| (s, kept[s].text.clone()));
        match (parts.len(), square) {
            (0, Some((_, s))) => {
                title = s;
                confidence = 0.4;
            }
            (0, None) => {
                title = squeeze(&all_text);
                confidence = 0.2;
            }
            (1, Some((at, s))) => {
                // `歌手【歌名】` or `【歌手】歌名` (artist and title)
                let text = parts[0].clone();
                let bracket_is_artist =
                    if is_channel(&text) { false } else { is_channel(&s) || at == 0 };
                confidence = if is_channel(&text) || is_channel(&s) { 0.92 } else { 0.62 };
                alternatives.push(if bracket_is_artist {
                    NamePair { title: s.clone(), artist: Some(text.clone()) }
                } else {
                    NamePair { title: text.clone(), artist: Some(s.clone()) }
                });
                (title, artist) = if bracket_is_artist { (text, Some(s)) } else { (s, Some(text)) };
            }
            (1, None) => {
                let text = parts[0].clone();
                let words: Vec<&str> = text.split(' ').collect();
                if let Some(c) = BY.captures(&text).filter(|c| is_channel(&c["a"])) {
                    title = squeeze(&c["t"]);
                    artist = Some(squeeze(&c["a"]));
                    confidence = 0.9;
                } else if let [a, t] = words[..]
                    && text.chars().any(is_cjk)
                {
                    // "歌手 歌名" (artist, then title) or the other way round.
                    if is_channel(a) || is_channel(t) {
                        let (a, t) = if is_channel(a) { (a, t) } else { (t, a) };
                        title = t.to_owned();
                        artist = Some(a.to_owned());
                        confidence = 0.9;
                    } else {
                        alternatives.push(NamePair { title: t.into(), artist: Some(a.into()) });
                        alternatives.push(NamePair { title: a.into(), artist: Some(t.into()) });
                        title = text;
                        confidence = 0.35;
                    }
                } else {
                    if let Some(c) = BY.captures(&text) {
                        alternatives.push(NamePair {
                            title: squeeze(&c["t"]),
                            artist: Some(squeeze(&c["a"])),
                        });
                    }
                    title = text;
                    confidence = 0.45;
                }
            }
            (n, _) => {
                let mine = parts.iter().position(|p| is_channel(p));
                let (a, t, c) = match mine {
                    Some(0) => (0, 1, 0.95),
                    Some(i) => (i, if i >= 2 { i - 1 } else { 0 }, 0.9),
                    None if sep == Sep::Dash => (0, 1, if n == 2 { 0.75 } else { 0.55 }),
                    None => (1, 0, if sep == Sep::Slash { 0.68 } else { 0.5 }),
                };
                title = parts[t].clone();
                artist = Some(parts[a].clone());
                confidence = c;
                if mine.is_none() {
                    alternatives
                        .push(NamePair { title: parts[a].clone(), artist: Some(parts[t].clone()) });
                }
            }
        }
    }

    if artist.is_none()
        && let Some((c, sure)) = &channel
        && *sure > 0.0
        && !found.flags.cover
    {
        artist = Some(c.clone());
        confidence = confidence.max(*sure);
    }
    // A cover channel is the singer, not the original artist.
    if found.flags.cover && artist.as_deref().is_some_and(is_channel) && found.performer.is_none() {
        found.performer = artist.take();
        confidence = confidence.min(0.5);
    }
    if found
        .performer
        .as_deref()
        .is_some_and(|p| artist.as_deref().is_some_and(|a| key(a) == key(p)))
    {
        artist = None;
    }

    let mut title = squeeze(&title);
    if !has_word(&title) {
        title = squeeze(&normalise(raw));
        if title.is_empty() {
            title = raw.trim().to_owned();
        }
        confidence = 0.1;
    }
    for t in translations {
        alternatives.push(NamePair { title: t, artist: artist.clone() });
    }
    let mut seen: Vec<String> = Vec::new();
    found.featuring.retain(|f| {
        let k = key(f);
        let new = !seen.contains(&k);
        seen.push(k);
        new
    });
    TitleGuess {
        title,
        artist: artist.filter(|a| has_word(a)),
        featuring: found.featuring,
        performer: found.performer,
        flags: found.flags,
        confidence,
        alternatives,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (video title, channel, expected title, expected artist, minimum confidence). All names are
    /// invented.
    type Case = (&'static str, Option<&'static str>, &'static str, Option<&'static str>, f32);

    const CASES: &[Case] = &[
        // English
        (
            "Mara Quill - Paper Lanterns (Official Music Video)",
            None,
            "Paper Lanterns",
            Some("Mara Quill"),
            0.7,
        ),
        (
            "Mara Quill - Paper Lanterns [Official Video] [4K]",
            Some("Mara Quill"),
            "Paper Lanterns",
            Some("Mara Quill"),
            0.9,
        ),
        (
            "Paper Lanterns - Mara Quill (Lyrics)",
            Some("MaraQuillVEVO"),
            "Paper Lanterns",
            Some("Mara Quill"),
            0.9,
        ),
        ("Paper Lanterns", Some("Mara Quill - Topic"), "Paper Lanterns", Some("Mara Quill"), 0.95),
        (
            "Paper Lanterns (Official Video)",
            Some("MaraQuillVEVO"),
            "Paper Lanterns",
            Some("Mara Quill"),
            0.9,
        ),
        (
            "Mara Quill – Paper Lanterns | Official Lyric Video",
            None,
            "Paper Lanterns",
            Some("Mara Quill"),
            0.7,
        ),
        (
            "The Low Tides - Harbor Song ft. Ines Varga (Audio)",
            None,
            "Harbor Song",
            Some("The Low Tides"),
            0.7,
        ),
        (
            "The Low Tides ft. Ines Varga & Dov - Harbor Song (Visualizer)",
            None,
            "Harbor Song",
            Some("The Low Tides"),
            0.7,
        ),
        (
            "The Low Tides - Harbor Song Official Music Video HD",
            None,
            "Harbor Song",
            Some("The Low Tides"),
            0.7,
        ),
        (
            "The Low Tides - Don't Say Never (Official Audio)",
            None,
            "Don't Say Never",
            Some("The Low Tides"),
            0.7,
        ),
        ("Ne-Vo - Half-Light", None, "Half-Light", Some("Ne-Vo"), 0.7),
        ("AB/CD - Voltage (Live at Rivergate 2019)", None, "Voltage", Some("AB/CD"), 0.7),
        (
            "🔥 Mara Quill - Paper Lanterns 🔥 #shorts #music",
            None,
            "Paper Lanterns",
            Some("Mara Quill"),
            0.7,
        ),
        // Japanese
        (
            "ミナト灯「夜のプリズム」Official Music Video",
            None,
            "夜のプリズム",
            Some("ミナト灯"),
            0.85,
        ),
        (
            "ミナト灯 『夜のプリズム』 MV",
            Some("ミナト灯 Official YouTube Channel"),
            "夜のプリズム",
            Some("ミナト灯"),
            0.95,
        ),
        ("【MV】夜のプリズム / ミナト灯", None, "夜のプリズム", Some("ミナト灯"), 0.6),
        ("夜のプリズム／ミナト灯【オリジナル曲】", None, "夜のプリズム", Some("ミナト灯"), 0.5),
        (
            "ミナト灯 - 夜のプリズム（TVアニメ「星屑レコード」オープニングテーマ）",
            None,
            "夜のプリズム",
            Some("ミナト灯"),
            0.7,
        ),
        (
            "TVアニメ「星屑レコード」オープニングテーマ ミナト灯「夜のプリズム」",
            None,
            "夜のプリズム",
            Some("ミナト灯"),
            0.8,
        ),
        (
            "【歌詞付き】ミナト灯 - 夜のプリズム【フル】",
            None,
            "夜のプリズム",
            Some("ミナト灯"),
            0.7,
        ),
        ("夜のプリズム Full", Some("user1234"), "夜のプリズム", None, 0.3),
        ("夜のプリズム Full 中字", Some("user1234"), "夜のプリズム", None, 0.3),
        ("夜のプリズム　フルサイズ", None, "夜のプリズム", None, 0.3),
        ("ミナト灯 - 夜のプリズム FULL【歌詞】", None, "夜のプリズム", Some("ミナト灯"), 0.7),
        ("Mara Quill - Half Full", None, "Half Full", Some("Mara Quill"), 0.7),
        ("Mara Quill - Paper Lanterns Full Audio", None, "Paper Lanterns", Some("Mara Quill"), 0.7),
        // Chinese
        (
            "林海晴 Haiqing Lin【紙飛機的夏天】Official Music Video",
            None,
            "紙飛機的夏天",
            Some("林海晴 Haiqing Lin"),
            0.6,
        ),
        (
            "林海晴 Haiqing Lin【紙飛機的夏天】官方完整版 MV",
            Some("林海晴 Haiqing Lin"),
            "紙飛機的夏天",
            Some("林海晴 Haiqing Lin"),
            0.9,
        ),
        (
            "林海晴《紙飛機的夏天》【動態歌詞】高音質",
            Some("歌詞小站"),
            "紙飛機的夏天",
            Some("林海晴"),
            0.85,
        ),
        ("林海晴 - 紙飛機的夏天『動態歌詞Lyrics』", None, "紙飛機的夏天", Some("林海晴"), 0.7),
        ("林海晴-紙飛機的夏天", None, "紙飛機的夏天", Some("林海晴"), 0.7),
        ("【林海晴】紙飛機的夏天", None, "紙飛機的夏天", Some("林海晴"), 0.6),
        ("【4K修復】林海晴 - 纸飞机的夏天 MV 无损音质", None, "纸飞机的夏天", Some("林海晴"), 0.7),
        ("林海晴 紙飛機的夏天", Some("林海晴"), "紙飛機的夏天", Some("林海晴"), 0.9),
        (
            "電影《長街》主題曲 林海晴《紙飛機的夏天》官方MV",
            None,
            "紙飛機的夏天",
            Some("林海晴"),
            0.8,
        ),
        ("林海晴 - 紙飛機的夏天 (電視劇《長街》片尾曲)", None, "紙飛機的夏天", Some("林海晴"), 0.7),
        // Korean
        ("HARU 하루 'Blue Signal' MV", Some("HARU"), "Blue Signal", Some("HARU 하루"), 0.9),
        ("하루 (HARU) - 푸른 신호 [가사/Lyrics]", None, "푸른 신호", Some("하루"), 0.7),
        ("[MV] 하루 - 푸른 신호", None, "푸른 신호", Some("하루"), 0.7),
        (
            "HARU - Blue Signal [Color Coded Lyrics Han|Rom|Eng]",
            None,
            "Blue Signal",
            Some("HARU"),
            0.7,
        ),
    ];

    #[test]
    fn words_to_search_for() {
        for (raw, want) in [
            ("ed sheeran perfect lyrics", "ed sheeran perfect"),
            ("ado うっせぇわ 가사 발음 해석", "ado うっせぇわ"),
            ("【4K】The Killers - Mr. Brightside (Official Video)", "The Killers Mr. Brightside"),
            ("[Karaoke] 張惠妹 聽海 伴奏 KTV", "張惠妹 聽海"),
            ("Lyrics", ""),
        ] {
            assert_eq!(search_text(raw), want, "{raw}");
        }
    }

    /// Words that are remarks elsewhere, inside or as the name of a song.
    #[test]
    fn names_that_look_like_remarks() {
        let mut bad = Vec::new();
        for (raw, title, artist) in [
            ("ミナト灯 - カラフル", "カラフル", Some("ミナト灯")),
            ("ミナト灯 - ビューティフル【MV】", "ビューティフル", Some("ミナト灯")),
            ("ミナト灯 - ディスカバー", "ディスカバー", Some("ミナト灯")),
            ("ミナト灯 - ドライブ", "ドライブ", Some("ミナト灯")),
            ("ミナト灯 - ドライブ - 歌詞", "ドライブ", Some("ミナト灯")),
            ("하루 - 드라이브", "드라이브", Some("하루")),
            ("Mara Quill - Special", "Special", Some("Mara Quill")),
            ("Mara Quill - Music (Official Video)", "Music", Some("Mara Quill")),
            ("ミナト灯「Special」MV", "Special", Some("ミナト灯")),
            ("Mara Quill - Video Games", "Video Games", Some("Mara Quill")),
            ("Mara Quill - Stay With Me", "Stay With Me", Some("Mara Quill")),
        ] {
            let g = parse_title(raw, None);
            if (g.title.as_str(), g.artist.as_deref(), g.flags)
                != (title, artist, VersionFlags::default())
            {
                bad.push(format!("{raw}: {:?} / {:?} {:?}", g.title, g.artist, g.flags));
            }
        }
        for (raw, want) in [
            ("Video Games Mara Quill lyrics", "Video Games Mara Quill"),
            ("full moon the low tides official video", "full moon the low tides"),
            ("mv 夜曲 林海晴", "夜曲 林海晴"),
            ("夜曲 官方 MV 林海晴 歌詞", "夜曲 林海晴"),
            ("good song mara quill", "good song mara quill"),
        ] {
            let got = search_text(raw);
            if got != want {
                bad.push(format!("search {raw}: {got}"));
            }
        }
        assert!(bad.is_empty(), "\n{}", bad.join("\n"));
        // Still remarks.
        assert_eq!(parse_title("夜のプリズム - Official Video", None).title, "夜のプリズム");
        assert_eq!(parse_title("夜のプリズム - Live", None).title, "夜のプリズム");
        for raw in
            ["ミナト灯 - 夜曲 (ライブ)", "ミナト灯 - 夜曲（武道館ライブ）", "하루 - 신호 (라이브)"]
        {
            assert!(parse_title(raw, None).flags.live, "{raw}");
        }
        assert!(parse_title("ミナト灯 - 夜曲 カバー", None).flags.cover);
    }

    #[test]
    fn splits_common_patterns() {
        let mut bad = Vec::new();
        for (raw, up, title, artist, min) in CASES {
            let g = parse_title(raw, *up);
            if g.title != *title || g.artist.as_deref() != *artist || g.confidence < *min {
                bad.push(format!(
                    "{raw}\n   got {:?} / {:?} ({})",
                    g.title, g.artist, g.confidence
                ));
            }
        }
        assert!(bad.is_empty(), "\n{}", bad.join("\n"));
    }

    #[test]
    fn unusual_input_is_not_trusted() {
        let g = parse_title("Live Wires Forever", Some("Some Uploader"));
        assert_eq!(
            (g.title.as_str(), g.artist, g.flags),
            ("Live Wires Forever", None, VersionFlags::default())
        );
        assert!(g.confidence < 0.6);
        let g = parse_title("林海晴 紙飛機的夏天", Some("歌詞小站"));
        assert!(g.confidence < 0.6);
        assert!(
            g.alternatives.contains(&NamePair {
                title: "紙飛機的夏天".into(),
                artist: Some("林海晴".into())
            })
        );
        for raw in [
            "",
            "   ",
            "【】",
            "!!!",
            "[MV]",
            "Official Music Video",
            "(((((",
            "「",
            "'",
            "#shorts",
            "- - -",
            "|||",
        ] {
            let g = parse_title(raw, None);
            assert!(g.confidence <= 0.5, "{raw}: {g:?}");
        }
    }

    #[test]
    fn detects_versions() {
        let on = |set: fn(&mut VersionFlags)| {
            let mut v = VersionFlags::default();
            set(&mut v);
            v
        };
        let mut bad = Vec::new();
        for (raw, want) in [
            ("Mara Quill - Paper Lanterns (Live at Rivergate)", on(|v| v.live = true)),
            ("Mara Quill - Paper Lanterns Live at Rivergate", on(|v| v.live = true)),
            ("林海晴《紙飛機的夏天》演唱會現場版", on(|v| v.live = true)),
            ("ミナト灯 - 夜のプリズム / THE FIRST TAKE", on(|v| v.live = true)),
            ("Mara Quill - Paper Lanterns (Kestrel Remix)", on(|v| v.remix = true)),
            ("【カラオケ】夜のプリズム / ミナト灯【off vocal】", on(|v| v.karaoke = true)),
            ("林海晴 - 紙飛機的夏天 (KTV 伴奏)", on(|v| v.karaoke = true)),
            ("Mara Quill - Paper Lanterns (Instrumental)", on(|v| v.karaoke = true)),
            ("하루 - 푸른 신호 [노래방]", on(|v| v.karaoke = true)),
            ("Mara Quill - Paper Lanterns (sped up)", on(|v| v.sped_up = true)),
            ("Mara Quill - Paper Lanterns (slowed + reverb)", on(|v| v.slowed = true)),
            ("Nightcore - Paper Lanterns", on(|v| v.nightcore = true)),
            ("Mara Quill - Paper Lanterns (Acoustic Version)", on(|v| v.acoustic = true)),
            ("ミナト灯「夜のプリズム」(TV Size)", on(|v| v.short = true)),
            ("【歌ってみた】夜のプリズム / covered by しおり", on(|v| v.cover = true)),
            ("하루 - 푸른 신호 (커버)", on(|v| v.cover = true)),
            // None of these is a version remark.
            ("Mara Quill - Live Wire Heart", VersionFlags::default()),
            ("Mara Quill - Under Cover", VersionFlags::default()),
            ("Mara Quill - Discover Me", VersionFlags::default()),
            ("The Mixers - Olive Tree", VersionFlags::default()),
        ] {
            let g = parse_title(raw, None);
            if g.flags != want {
                bad.push(format!("{raw}: {:?}", g.flags));
            }
        }
        assert!(bad.is_empty(), "\n{}", bad.join("\n"));
        let f = |s: &str| parse_title(s, None).flags;
        assert!(f("a (Live)").differs_from_studio() && !f("a (karaoke)").differs_from_studio());
    }

    #[test]
    fn an_opening_without_credits_is_no_singer() {
        let g = parse_title(
            "TVアニメ「星の庭」ノンクレジットOP / ミナト灯「夜のプリズム」",
            Some("星の庭 公式"),
        );
        assert_eq!((g.title.as_str(), g.artist.as_deref()), ("夜のプリズム", Some("ミナト灯")));
    }
    #[test]
    fn versions_are_shown_as_they_are_written() {
        for (raw, title, want) in [
            (
                "Mara Quill - Paper Lanterns Live at Rivergate",
                "Paper Lanterns",
                "Paper Lanterns (Live at Rivergate)",
            ),
            (
                "Mara Quill - Paper Lanterns (Official Live Video)",
                "Paper Lanterns",
                "Paper Lanterns (Live)",
            ),
            ("Mara Quill - Live Forever (Live) [4K]", "Live Forever", "Live Forever (Live)"),
            (
                "【カラオケ】夜のプリズム / ミナト灯【off vocal】",
                "夜のプリズム",
                "夜のプリズム (カラオケ) (off vocal)",
            ),
            ("Nightcore - Paper Lanterns", "Paper Lanterns", "Paper Lanterns (Nightcore)"),
            (
                "Mara Quill - Paper Lanterns (Live)",
                "Paper Lanterns (Live)",
                "Paper Lanterns (Live)",
            ),
            (
                "Paper Lanterns (Live at Rivergate)",
                "Paper Lanterns (Live)",
                "Paper Lanterns (Live)",
            ),
            (
                "Mara Quill - Paper Lanterns (Official Video) [4K] full ver.",
                "Paper Lanterns",
                "Paper Lanterns",
            ),
            ("ドライブ - ミナト灯", "ドライブ", "ドライブ"),
            ("Karaoke", "Karaoke", "Karaoke"),
            ("", "Paper Lanterns", "Paper Lanterns"),
        ] {
            assert_eq!(with_version(title, raw), want, "{raw}");
        }
        for raw in ["é́ - ß live", "【", "(((live", "cover by", "\u{202e}live - def", "with İ remix"]
        {
            let _ = with_version(raw, raw);
        }
    }

    #[test]
    fn covers_do_not_claim_the_singer_wrote_it() {
        let g = parse_title("【歌ってみた】夜のプリズム / covered by しおり", Some("しおり"));
        assert_eq!(
            (g.title.as_str(), g.artist, g.performer.as_deref()),
            ("夜のプリズム", None, Some("しおり"))
        );
        let g = parse_title("Mara Quill - Paper Lanterns (Cover by Jo Fenn)", Some("Jo Fenn"));
        assert_eq!(
            (g.title.as_str(), g.artist.as_deref(), g.performer.as_deref()),
            ("Paper Lanterns", Some("Mara Quill"), Some("Jo Fenn"))
        );
    }

    #[test]
    fn featured_artists_are_separated() {
        let g = parse_title("The Low Tides - Harbor Song (feat. Ines Varga & Dov)", None);
        assert_eq!(
            (g.title.as_str(), g.featuring),
            ("Harbor Song", vec!["Ines Varga".to_owned(), "Dov".to_owned()])
        );
        let g = parse_title("The Low Tides ft. Ines Varga - Harbor Song", None);
        assert_eq!(
            (g.title.as_str(), g.artist.as_deref(), g.featuring),
            ("Harbor Song", Some("The Low Tides"), vec!["Ines Varga".to_owned()])
        );
        let g = parse_title("Soft Craft - Left Shift", None);
        assert!(g.featuring.is_empty() && g.title == "Left Shift");
    }

    #[test]
    fn translations_become_alternatives() {
        let g = parse_title("ミナト灯 - 夜のプリズム (Night Prism)", None);
        assert_eq!(g.title, "夜のプリズム");
        assert!(g.alternatives.iter().any(|a| a.title == "Night Prism"));
    }

    #[test]
    fn never_panics_on_odd_unicode() {
        for raw in [
            "é́ - ß",
            "İ (with İx) - x",
            "\u{202e}abc - def",
            "with İ",
            "（with ＡＢ）- x",
            "𠮷野 - 𠮷",
            "a'b 'c",
            "'''",
            "《《a》",
        ] {
            let _ = parse_title(raw, Some(raw));
        }
        let long = "【".repeat(500) + &"「a".repeat(500);
        let _ = parse_title(&long, None);
    }
}
