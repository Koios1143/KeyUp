//! From the text around a recording to the name of a song: what the title model read, the lyrics found with it, and
//! the names to offer or to use once something confirms the song. Public for `examples/titles.rs`, which measures it.

use crate::{Result, names, ports::{Found, LyricQuery, LyricsPort}};
use kara_core::{LyricCandidate, LyricOrigin};
use kara_lyrics::text::is_han;
use kara_ml::{TitleAnswer, TitleQuestion, titles::ground};
use tokio_util::sync::CancellationToken;

/// Synced lyrics are made for one recording; a music video with an intro is another one.
pub const SAME_LENGTH_MS: u32 = 2000;
/// How many names are offered when nothing is certain.
pub const CHOICES: usize = 3;

/// One way to read the names of a song, with other pairs of title and artist to search for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reading { pub title: String, pub artist: String, pub aliases: Vec<(String, String)> }

/// What the title model read. `None` if it found no title: then the rules have to do.
pub fn reading(answer: &TitleAnswer, about: &TitleQuestion) -> Option<Reading> {
    // "Track 01" and "Unknown artist" are in the text as well.
    let artist = answer.artist.clone().filter(|a| names::meaningful(a)).unwrap_or_default();
    let title = answer.title.clone().filter(|t| names::known(t, &artist))?;
    let mut aliases = vec![];
    // The channel may be the singer or anybody else, so it helps to search but is not a name to show.
    let artist = if artist.is_empty() || in_text(about, &artist) { artist } else { aliases.push((title.clone(), artist)); String::new() };
    // These are searched for anyway.
    let plain = [format!("{title} {artist}"), format!("{artist} {title}"), title.clone()];
    for q in &answer.queries { if !plain.iter().any(|p| names::same(p, q)) && aliases.len() < 4 { aliases.push((q.clone(), String::new())) } }
    Some(Reading { title, artist, aliases })
}
fn in_text(about: &TitleQuestion, artist: &str) -> bool { ground(&TitleQuestion { uploader: None, ..about.clone() }.texts(), artist).is_some() }

/// Searches for lyrics by name. Only if nothing usable turns up, the title goes in as it was written.
pub async fn look_up(port: &dyn LyricsPort, q: &LyricQuery, about: Option<&TitleQuestion>, cancel: &CancellationToken) -> Result<Found> {
    let first = port.search(q, cancel).await?;
    if first.promising > 0 { return Ok(first) }
    let Some(about) = about else { return Ok(first) };
    let text = kara_media::title::search_text(&about.title);
    if text.is_empty() || [q.title.clone(), format!("{} {}", q.title, q.artist), format!("{} {}", q.artist, q.title)].iter().any(|t| names::same(t, &text)) { return Ok(first) }
    let mut second = match port.search(&LyricQuery { title: text, artist: String::new(), aliases: vec![], ..q.clone() }, cancel).await { Ok(f) => f, Err(e) if e.is_cancelled() => return Err(e), Err(_) => return Ok(first) };
    // The text holds more than the title, so a song of which it names both comes before others that sound alike.
    let texts = about.texts();
    let rest = second.candidates.split_off(second.promising.min(second.candidates.len()));
    second.candidates.sort_by_key(|c| canonical_title(&texts, &c.title).is_none() || canonical_artist(&texts, &c.artist).is_none());
    for c in rest.into_iter().chain(first.candidates) { if !second.candidates.iter().any(|x| x.origin == c.origin && x.external_id == c.external_id) { second.candidates.push(c) } }
    Ok(second)
}

/// The spelling to use for a name from a lyrics database that also occurs in the text. Capitals and punctuation come
/// from the database, Chinese characters stay as they are in the text (traditional or simplified).
fn canonical(texts: &[&str], name: &str) -> Option<String> {
    let name = name.trim();
    ground(texts, name).map(|g| if g.chars().any(is_han) { g } else { name.to_string() })
}
/// See [`canonical`]; without a note in brackets if only the name before it occurs in the text.
pub fn canonical_title(texts: &[&str], title: &str) -> Option<String> {
    canonical(texts, title).or_else(|| canonical(texts, title.split(['(', '（', '[', '【']).next().filter(|t| !t.trim().is_empty())?))
}
/// See [`canonical`]; of several artists, those that occur in the text.
pub fn canonical_artist(texts: &[&str], artist: &str) -> Option<String> {
    canonical(texts, artist).or_else(|| {
        let some: Vec<String> = artist.split(['/', '、', '&', ',', ';', '，']).filter_map(|a| canonical(texts, a)).collect();
        (!some.is_empty()).then(|| some.join(" / "))
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion { pub title: String, pub artist: String, /** `None` if no database has it like this. */ pub origin: Option<LyricOrigin> }

/// The names worth offering, best first: songs that were found under the name that was read, that name itself, then
/// whatever else was found.
pub fn suggest(port: &dyn LyricsPort, about: Option<&TitleQuestion>, read: &Reading, found: &[LyricCandidate]) -> Vec<Suggestion> {
    let texts = about.map(TitleQuestion::texts).unwrap_or_default();
    let alike = |c: &LyricCandidate| port.title_fit(&read.title, &c.title) >= 0.9 && (read.artist.is_empty() || port.same_artist(&read.artist, &c.artist));
    let name = |c: &LyricCandidate| Suggestion {
        title: canonical_title(&texts, &c.title).unwrap_or_else(|| if alike(c) { read.title.clone() } else { c.title.trim().into() }),
        artist: canonical_artist(&texts, &c.artist).unwrap_or_else(|| if port.same_artist(&read.artist, &c.artist) { read.artist.clone() } else { c.artist.trim().into() }),
        origin: Some(c.origin),
    };
    let mut good: Vec<&LyricCandidate> = found.iter().filter(|c| alike(c)).collect();
    good.sort_by_key(|c| canonical_artist(&texts, &c.artist).is_none());
    let own = Suggestion { title: read.title.clone(), artist: read.artist.clone(), origin: None };
    let mut all: Vec<Suggestion> = vec![];
    for s in good.into_iter().map(name).chain((!own.title.is_empty()).then_some(own)).chain(found.iter().map(name)) {
        let known = |x: &Suggestion| names::same(&x.title, &s.title) && (names::same(&x.artist, &s.artist) || s.artist.is_empty() || port.same_artist(&x.artist, &s.artist));
        if all.len() < CHOICES && !s.title.is_empty() && !all.iter().any(known) { all.push(s) }
    }
    all
}

/// The name of a song that nothing has listened to, with the database entry that confirms it: title and artist must
/// both be those that were read, the artist must occur in the text, and the length be that of the recording. `None` if
/// nothing does, or if another entry for this title names someone else who is in the text as well.
pub fn confirmed<'a>(port: &dyn LyricsPort, about: &TitleQuestion, read: &Reading, found: &'a [LyricCandidate], duration_ms: u32) -> Option<(String, String, &'a LyricCandidate)> {
    let texts = about.texts();
    // "CLANNAD" by "CLANNAD": the same words twice are one name, not two that agree.
    if names::same(&read.title, &read.artist) { return None }
    let titled = || found.iter().filter(|c| port.title_fit(&read.title, &c.title) >= 0.9);
    // Entries with the title among the artists are badly filled in.
    let singer = |c: &LyricCandidate| canonical_artist(&texts, &c.artist).filter(|_| ground(&[&c.artist], &read.title).is_none());
    let (c, artist) = titled().filter(|c| c.duration_ms.is_some_and(|d| d.abs_diff(duration_ms) <= SAME_LENGTH_MS) && port.same_artist(&read.artist, &c.artist)).find_map(|c| Some((c, singer(c)?)))?;
    // The name of a series or a composer may stand next to that of the singer, and databases have songs under both.
    // Side by side in the text they are one person: "米津玄師 Kenshi Yonezu".
    let one = |a: &str, b: &str| port.same_artist(a, b) || port.same_artist(b, a) || ground(&[a], b).is_some() || [format!("{a} {b}"), format!("{b} {a}")].iter().any(|n| ground(&texts, n).is_some());
    // The channel is often someone else, who may even have sent in the lyrics.
    let own = TitleQuestion { uploader: None, ..about.clone() };
    let own = own.texts();
    if titled().any(|x| canonical_artist(&own, &x.artist).is_some_and(|n| !names::same(&n, &read.title) && !one(&n, &read.artist))) { return None }
    Some((canonical_title(&texts, &c.title).unwrap_or_else(|| read.title.clone()), artist, c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeLyrics;
    fn about(title: &str, uploader: &str) -> TitleQuestion { TitleQuestion { title: title.into(), uploader: Some(uploader.into()), ..Default::default() } }
    fn found(names: &[(&str, &str)]) -> Vec<LyricCandidate> {
        names.iter().enumerate().map(|(i, (t, a))| LyricCandidate { origin: LyricOrigin::Lrclib, external_id: i.to_string(), title: (*t).into(), artist: (*a).into(), duration_ms: None, has_line_sync: false, has_word_sync: false, match_score: None, preview: String::new() }).collect()
    }
    fn pairs(v: &[Suggestion]) -> Vec<(&str, &str)> { v.iter().map(|s| (s.title.as_str(), s.artist.as_str())).collect() }

    #[test]
    fn a_channel_is_searched_for_but_not_shown() {
        let a = TitleAnswer { title: Some("櫻ノ詩".into()), artist: Some("someone".into()), queries: vec!["櫻ノ詩".into(), "櫻ノ詩 Full".into()] };
        let r = reading(&a, &about("櫻ノ詩 Full", "someone")).unwrap();
        assert_eq!((r.artist.as_str(), r.aliases), ("", vec![("櫻ノ詩".into(), "someone".into()), ("櫻ノ詩 Full".into(), String::new())]));
        assert_eq!(reading(&a, &about("someone - 櫻ノ詩", "someone")).unwrap().artist, "someone");
        assert_eq!(reading(&TitleAnswer { title: Some("Track 01".into()), ..Default::default() }, &about("Track 01", "")), None);
    }

    #[test]
    fn spelling_comes_from_the_database_and_script_from_the_text() {
        let t = ["mr brightside - the killers", "周杰倫 晴天 (Official)", "DAOKO×米津玄師 打上花火"];
        assert_eq!(canonical_title(&t, "Mr. Brightside").as_deref(), Some("Mr. Brightside"));
        assert_eq!(canonical_title(&t, "晴天 (Live)").as_deref(), Some("晴天"));
        assert_eq!(canonical_title(&t, "Qing Tian"), None);
        assert_eq!(canonical_artist(&t, "周杰伦").as_deref(), Some("周杰倫"));
        assert_eq!(canonical_artist(&t, "DAOKO / 米津玄师").as_deref(), Some("DAOKO×米津玄師"));
        assert_eq!(canonical_artist(&t, "The Killers、Someone").as_deref(), Some("The Killers"));
    }

    /// Every recorded title, for a recording as long as any of the entries found: as the model read it, and with each
    /// word of the text taken for the artist.
    #[test]
    fn no_wrong_artist_is_confirmed() {
        let all = crate::testing::Recorded::all();
        assert_eq!(all.len(), 80);
        let (mut wrong, mut stored) = (vec![], 0);
        for r in &all {
            let (q, found) = (about(&r.title, &r.uploader), r.found());
            let port = FakeLyrics::default();
            *port.recorded.lock().unwrap() = found.clone();
            // The others are never looked at, and there are many.
            let found: Vec<_> = found.into_iter().filter(|c| port.title_fit(&r.read.0, &c.title) >= 0.9).collect();
            let words = r.title.split(|c: char| c.is_whitespace() || "【】《》「」『』[]()／/｜|,-".contains(c)).filter(|w| !w.is_empty()).map(String::from);
            let mut any = false;
            for (n, artist) in std::iter::once(r.read.1.clone()).chain(words).enumerate() {
                // At any other length nothing can be confirmed.
                let mut lengths: Vec<u32> = found.iter().filter(|c| port.same_artist(&artist, &c.artist)).filter_map(|c| c.duration_ms).collect();
                lengths.sort_unstable();
                lengths.dedup();
                let read = Reading { title: r.read.0.clone(), artist, aliases: vec![] };
                for d in &lengths {
                    let Some((_, a, _)) = confirmed(&port, &q, &read, &found, *d) else { continue };
                    any |= n == 0;
                    if !r.right(&a) { wrong.push(format!("{} -> {} from {}", r.title, a, read.artist)) }
                }
            }
            stored += u32::from(any);
        }
        wrong.dedup();
        assert!(wrong.is_empty(), "{wrong:#?}");
        assert_eq!(stored, 64);
    }

    #[test]
    fn three_names_to_choose_from() {
        let port = FakeLyrics::default();
        let q = about("hello by adele", "x");
        let r = Reading { title: "hello".into(), ..Default::default() };
        let f = found(&[("Hello", "Lionel"), ("Hello", "Adele"), ("Goodbye", "Adele"), ("Other", "Z")]);
        assert_eq!(pairs(&suggest(&port, Some(&q), &r, &f)), [("Hello", "Adele"), ("Hello", "Lionel"), ("Goodbye", "Adele")]);
        // Nothing found under that name: it is offered as it was read.
        let r = Reading { title: "hello".into(), artist: "me".into(), aliases: vec![] };
        assert_eq!(pairs(&suggest(&port, Some(&q), &r, &found(&[("Goodbye", "Adele")]))), [("hello", "me"), ("Goodbye", "Adele")]);
    }
}
