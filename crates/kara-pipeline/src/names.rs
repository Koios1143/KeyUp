//! Which names say something about a song. Searching for lyrics with `audio` or `錄音 3` finds other people's songs.

use kara_core::Lang;

/// False for names that a program made up, numbers alone, and random characters.
pub fn meaningful(name: &str) -> bool {
    // "track01" says no more than "track 01".
    let word = name.trim_end_matches(|c: char| c.is_ascii_digit());
    !name.contains('\u{FFFD}') && !name.starts_with("WhatsApp ") && kara_lyrics::is_meaningful_name(name) && kara_lyrics::is_meaningful_name(word)
}

/// Whether title and artist together name a song. With an artist, "Music" and "22" are songs, but "Track 01" is not.
pub fn known(title: &str, artist: &str) -> bool {
    let numbered = || title.contains(|c: char| c.is_ascii_digit()) && title.contains(char::is_alphabetic);
    meaningful(title) || !artist.is_empty() && !title.trim().is_empty() && !numbered()
}

/// Chinese sites add a translation to foreign titles: `夜に駆ける (向夜晚奔去)`. Versions such as `(Live)` stay.
pub fn without_translation(title: &str, lang: Lang) -> &str {
    let title = title.trim();
    if matches!(lang, Lang::Zh | Lang::Yue | Lang::Nan | Lang::Unknown) { return title }
    let Some(inner) = title.strip_suffix([')', '）']) else { return title };
    let Some((name, note)) = inner.rsplit_once(['(', '（']) else { return title };
    let han = |c: char| matches!(c, '\u{3400}'..='\u{9FFF}');
    if note.chars().any(han) && note.chars().all(|c| han(c) || !c.is_alphanumeric()) && !name.trim().is_empty() { name.trim() } else { title }
}

/// Same name apart from case, spaces and punctuation.
pub fn same(a: &str, b: &str) -> bool {
    let n = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    n(a) == n(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn made_up_names() {
        let mut wrong = vec![];
        for n in ["audio", "aaa", "Track 01", "track01", "錄音", "新しい録音 3", "Recording (2)", "12345", "2024-05-01 20.11.33", "VID_20240501_201133", "3f2a9c41b7", "01a2a53e-20f1-735e-a7f8-586b515a306f", "WhatsApp Audio 2024-05-01 at 20.11.33", "", "---", "qwrtpsd", "x", "未命名", "音軌 3", "녹음 5", "\u{FFFD}\u{FFFD}abc", "final mix 2", "videoplayback (1)", "Untitled"] { if meaningful(n) { wrong.push(n) } }
        for n in ["Lemon", "愛", "櫻ノ詩", "Feel (Stripped)", "99 Luftballons", "夜に駆ける", "Hello", "TWICE", "봄날", "Sound of Silence", "Track of My Tears", "7 rings", "録音された恋", "MMMBop", "365 days", "24K Magic", "24K_Magic", "4K Dreams", "Audio Adrenaline"] { if !meaningful(n) { wrong.push(n) } }
        assert!(wrong.is_empty(), "{wrong:?}");
        assert!(known("Music", "Madonna") && known("22", "Taylor Swift") && !known("Track 01", "Adele") && !known("Music", "") && !known("", "Adele"));
        for (t, n) in [("夜に駆ける (向夜晚奔去)", "夜に駆ける"), ("歌（樱之诗）", "歌"), ("Song (Live)", "Song (Live)"), ("歌 (弾き語り)", "歌 (弾き語り)"), ("(樱)", "(樱)")] { assert_eq!(without_translation(t, Lang::Ja), n) }
        assert_eq!(without_translation("歌 (現場版)", Lang::Zh), "歌 (現場版)");
        assert!(same("Let It Go!", "let it go") && !same("Lemon", "Melon"));
    }
}
