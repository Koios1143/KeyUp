//! Live, remix, cover, TV size and the like, from `examples/versions.json`: names made up for these
//! tests. The title model reads the same titles with
//! `cargo run -p kara-pipeline --example titles -- examples/versions.json`.

use crate::{
    adapters,
    naming::{self, Reading},
    testing::FakeLyrics,
};
use kara_core::{LyricCandidate, LyricOrigin};
use kara_lyrics::{SongQuery, rank::Ranker};
use kara_ml::TitleQuestion;

#[derive(serde::Deserialize)]
struct Case {
    g: String,
    title: String,
    uploader: String,
    duration_ms: u32,
    titles: Vec<String>,
    artists: Vec<Option<String>>,
    /** The title to store. */
    shown: String,
    /** The artist that may be stored. */
    stored: String,
    /** Whose song it is, if someone else sings it here. */
    original: Option<String>,
    /** How many of `found` have the words of this recording. */
    right: usize,
    found: Vec<(String, String, u32)>,
}
fn all() -> Vec<Case> {
    serde_json::from_str(include_str!("../examples/versions.json")).unwrap()
}
impl Case {
    fn about(&self) -> TitleQuestion {
        TitleQuestion {
            title: self.title.clone(),
            uploader: Some(self.uploader.clone()),
            ..Default::default()
        }
    }
    fn artist(&self) -> String {
        self.original.clone().or_else(|| self.artists[0].clone()).unwrap_or_default()
    }
    fn found(&self) -> Vec<LyricCandidate> {
        self.found
            .iter()
            .enumerate()
            .map(|(i, (t, a, d))| LyricCandidate {
                origin: LyricOrigin::Netease,
                external_id: i.to_string(),
                title: t.clone(),
                artist: a.clone(),
                duration_ms: Some(*d),
                has_line_sync: true,
                has_word_sync: false,
                match_score: None,
                preview: String::new(),
            })
            .collect()
    }
}

#[test]
fn the_right_song_comes_first() {
    let mut bad = vec![];
    for c in all() {
        // As the pipeline asks: with the name as it is stored, and the other names in the text.
        let mut q = SongQuery::new(c.shown.as_str(), c.artist()).duration(c.duration_ms);
        q.title_aliases = kara_media::parse_title(&c.title, None)
            .alternatives
            .into_iter()
            .map(|a| a.title)
            .collect();
        let r = Ranker::new(&q);
        let scores: Vec<f32> =
            c.found.iter().map(|(t, a, d)| r.score(t, &[], a, Some(*d))).collect();
        let worst = scores[..c.right].iter().copied().fold(1.0, f32::min);
        let other = scores[c.right..].iter().copied().fold(0.0, f32::max);
        if worst < 0.6 || worst <= other {
            bad.push(format!("{} {}: {scores:.2?}", c.g, c.title))
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn the_version_stays_in_the_title() {
    let mut bad = vec![];
    for c in all() {
        // Whether rules or the model read the title.
        for title in &c.titles {
            let shown = naming::titled(Some(&c.about()), title);
            let want = if title == &c.titles[0] {
                c.shown.clone()
            } else {
                c.shown.replace(&c.titles[0], title)
            };
            if shown != want {
                bad.push(format!("{}: {shown} instead of {want}", c.title))
            }
            // Once is enough.
            assert_eq!(naming::titled(Some(&c.about()), &shown), shown);
        }
        // It is still the same song.
        for t in &c.titles {
            let fit = adapters::title_fit(&c.shown, t);
            if fit < 0.9 && t == &c.titles[0] {
                bad.push(format!("{} and {t}: {fit}", c.shown))
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Whatever the length, whoever is in the databases.
#[test]
fn nobody_is_said_to_sing_what_someone_else_sings() {
    let mut bad = vec![];
    let mut named = 0;
    for c in all() {
        let port = FakeLyrics::default();
        *port.recorded.lock().unwrap() = c.found();
        let about = c.about();
        for artist in c.artists.iter().flatten().chain(&c.original) {
            let read = Reading {
                title: naming::titled(Some(&about), &c.titles[0]),
                artist: artist.clone(),
                aliases: vec![],
            };
            for (.., d) in &c.found {
                let Some((t, a, _)) = naming::confirmed(&port, &about, &read, &c.found(), *d)
                else {
                    continue;
                };
                named += 1;
                if !(adapters::same_artist(&a, &c.stored) || a == c.stored)
                    || naming::titled(Some(&about), &t) != c.shown
                        && adapters::title_fit(&t, &c.titles[0]) < 0.9
                {
                    bad.push(format!("{}: {t} by {a}", c.title))
                }
            }
            if let Some(o) = &c.original {
                for s in naming::suggest(&port, Some(&about), &read, &c.found()) {
                    if adapters::same_artist(&s.artist, o) {
                        bad.push(format!("{}: {} is offered as the singer", c.title, s.artist))
                    }
                }
            }
        }
    }
    assert!(bad.is_empty() && named > 20, "{named} {bad:#?}");
}
