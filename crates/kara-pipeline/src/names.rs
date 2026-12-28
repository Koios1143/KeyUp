//! Which names say something about a song. Searching for lyrics with `audio` or `錄音 3` finds other
//! people's songs.

use kara_core::Lang;

/// False for names that a program made up, numbers alone, and random characters.
pub fn meaningful(name: &str) -> bool {
    // "track01" says no more than "track 01".
    let word = name.trim_end_matches(|c: char| c.is_ascii_digit());
    !name.contains('\u{FFFD}')
        && !name.starts_with("WhatsApp ")
        && !without_site(name).is_empty()
        && kara_lyrics::is_meaningful_name(name)
        && kara_lyrics::is_meaningful_name(word)
}

/// The same for the name of an artist. Tags use a few words for "nobody in particular".
pub fn is_artist(name: &str) -> bool {
    const NOBODY: [&str; 14] = [
        "variousartists",
        "various",
        "va",
        "unknown",
        "unknownartist",
        "群星",
        "合輯",
        "合辑",
        "未知藝人",
        "未知艺人",
        "未知艺术家",
        "未知藝術家",
        "アーティスト不明",
        "不明なアーティスト",
    ];
    let plain: String =
        name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    meaningful(name) && !NOBODY.contains(&plain.as_str())
}

/// The address of a website, as download sites write it into tags. `will.i.am` is not one.
fn is_site(word: &str) -> bool {
    const ENDS: [&str; 20] = [
        "com", "net", "org", "cc", "info", "ru", "cn", "tw", "vip", "top", "xyz", "club", "site",
        "online", "biz", "pw", "ws", "su", "ua", "la",
    ];
    let w = word.to_ascii_lowercase();
    let w = w.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    if w.starts_with("http://") || w.starts_with("https://") || w.starts_with("www.") {
        return true;
    }
    let host = w.split('/').next().unwrap_or_default();
    host.rsplit_once('.').is_some_and(|(name, end)| {
        ENDS.contains(&end)
            && name.len() > 1
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
    })
}
/// `text` without the websites in it, together with their brackets: `Song [www.example.com]`. May
/// be empty.
pub fn without_site(text: &str) -> String {
    if !text.contains('.') {
        return text.trim().into();
    }
    let sites = |s: &str| s.split(|c: char| c.is_whitespace() || "|,，、".contains(c)).any(is_site);
    let mut s = text.trim().to_string();
    let mut found = false;
    for (open, close) in [('[', ']'), ('(', ')'), ('【', '】'), ('（', '）'), ('「', '」')] {
        let mut from = 0;
        while let Some(a) = s[from..].find(open).map(|a| a + from) {
            let Some(b) = s[a..].find(close).map(|b| a + b + close.len_utf8()) else { break };
            if sites(&s[a + open.len_utf8()..b - close.len_utf8()]) {
                s.replace_range(a..b, " ");
                found = true
            } else {
                from = b
            }
        }
    }
    let mut words = vec![];
    for w in s.split_whitespace() {
        // "Song-www.example.com"
        let at = w.find("www.").or_else(|| w.find("http")).filter(|i| is_site(&w[*i..]));
        if at.is_none() && !is_site(w) {
            words.push(w);
            continue;
        }
        found = true;
        words.extend(at.map(|i| &w[..i]).filter(|w| !w.is_empty()));
    }
    if !found {
        return s;
    }
    words.join(" ").trim_matches(|c: char| c.is_whitespace() || "-_|–—·:@~/".contains(c)).into()
}

/// Whether title and artist together name a song. With an artist, "Music" and "22" are songs, but
/// "Track 01" is not.
pub fn known(title: &str, artist: &str) -> bool {
    let numbered =
        || title.contains(|c: char| c.is_ascii_digit()) && title.contains(char::is_alphabetic);
    meaningful(title) || !artist.is_empty() && !title.trim().is_empty() && !numbered()
}

/// Chinese sites add a translation to foreign titles: `夜に駆ける (向夜晚奔去)`. Versions such as `(Live)`
/// stay.
pub fn without_translation(title: &str, lang: Lang) -> &str {
    let title = title.trim();
    if matches!(lang, Lang::Zh | Lang::Yue | Lang::Nan | Lang::Unknown) {
        return title;
    }
    let Some(inner) = title.strip_suffix([')', '）']) else { return title };
    let Some((name, note)) = inner.rsplit_once(['(', '（']) else { return title };
    let han = |c: char| matches!(c, '\u{3400}'..='\u{9FFF}');
    if note.chars().any(han)
        && note.chars().all(|c| han(c) || !c.is_alphanumeric())
        && !name.trim().is_empty()
    {
        name.trim()
    } else {
        title
    }
}

/// Same name apart from case, spaces and punctuation.
pub fn same(a: &str, b: &str) -> bool {
    let n = |s: &str| {
        s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>()
    };
    n(a) == n(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn made_up_names() {
        let mut wrong = vec![];
        for n in [
            "audio",
            "aaa",
            "Track 01",
            "track01",
            "錄音",
            "新しい録音 3",
            "Recording (2)",
            "12345",
            "2024-05-01 20.11.33",
            "VID_20240501_201133",
            "3f2a9c41b7",
            "01a2a53e-20f1-735e-a7f8-586b515a306f",
            "WhatsApp Audio 2024-05-01 at 20.11.33",
            "",
            "---",
            "qwrtpsd",
            "x",
            "未命名",
            "音軌 3",
            "녹음 5",
            "\u{FFFD}\u{FFFD}abc",
            "final mix 2",
            "videoplayback (1)",
            "Untitled",
        ] {
            if meaningful(n) {
                wrong.push(n)
            }
        }
        for n in [
            "Lemon",
            "愛",
            "櫻ノ詩",
            "Feel (Stripped)",
            "99 Luftballons",
            "夜に駆ける",
            "Hello",
            "TWICE",
            "봄날",
            "Sound of Silence",
            "Track of My Tears",
            "7 rings",
            "録音された恋",
            "MMMBop",
            "365 days",
            "24K Magic",
            "24K_Magic",
            "4K Dreams",
            "Audio Adrenaline",
        ] {
            if !meaningful(n) {
                wrong.push(n)
            }
        }
        assert!(wrong.is_empty(), "{wrong:?}");
        for n in ["www.example.com", "example.net", "[EXAMPLE.CC]", "http://example.com/mp3"] {
            assert!(!meaningful(n), "{n}")
        }
        for (t, n) in [
            ("Song [www.example.com]", "Song"),
            ("【example.cc】歌", "歌"),
            ("Song - example.com", "Song"),
            ("Song-www.example.com", "Song"),
            ("will.i.am", "will.i.am"),
            ("Mr. Blue", "Mr. Blue"),
            ("S.O.S.", "S.O.S."),
            ("歌 (Live)", "歌 (Live)"),
            ("Vol.2", "Vol.2"),
        ] {
            assert_eq!(without_site(t), n)
        }
        for a in [
            "Unknown Artist",
            "未知歌手",
            "未知艺术家",
            "Various Artists",
            "V.A.",
            "群星",
            "<unknown>",
            "example.com",
        ] {
            assert!(!is_artist(a), "{a}")
        }
        assert!(is_artist("will.i.am") && is_artist("Adele") && is_artist("星街すいせい"));
        assert!(
            known("Music", "Madonna")
                && known("22", "Taylor Swift")
                && !known("Track 01", "Adele")
                && !known("Music", "")
                && !known("", "Adele")
        );
        for (t, n) in [
            ("夜に駆ける (向夜晚奔去)", "夜に駆ける"),
            ("歌（樱之诗）", "歌"),
            ("Song (Live)", "Song (Live)"),
            ("歌 (弾き語り)", "歌 (弾き語り)"),
            ("(樱)", "(樱)"),
        ] {
            assert_eq!(without_translation(t, Lang::Ja), n)
        }
        assert_eq!(without_translation("歌 (現場版)", Lang::Zh), "歌 (現場版)");
        assert!(same("Let It Go!", "let it go") && !same("Lemon", "Melon"));
    }
}
