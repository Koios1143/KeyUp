use crate::{Id, ImportMode, UnixMs};
use std::collections::BTreeMap;

model! {
    #[derive(Default)]
    pub enum Lang {
        #[default]
        Unknown,
        Zh,
        Yue,
        Nan,
        Ja,
        En,
        Ko,
        Other,
    }
}
model! {
    /// Where a song came from. Values this version does not know are read as `Other`.
    pub enum Platform {
        Youtube,
        Bilibili,
        /// The user's own music servers, see [`crate::MusicServer`].
        Jellyfin,
        Subsonic,
        Plex,
        Local,
        #[serde(other)]
        Other,
    }
}
impl Platform {
    /// From one of the user's own music servers.
    pub fn is_music_server(self) -> bool {
        matches!(self, Self::Jellyfin | Self::Subsonic | Self::Plex)
    }
}
model! {
    /** `Male` and `Female` exist only for male-female duet songs; the two add up to `Vocals`. */
    pub enum StemKind {
        Original,
        Instrumental,
        Vocals,
        Lead,
        Backing,
        Male,
        Female,
    }
}
model! {
    /** In duet songs, play the guide vocals of only one of the two. */
    pub enum GuideVoice {
        Male,
        Female,
    }
}
model! {
    #[derive(Default)]
    pub enum LyricOrigin {
        #[default]
        None,
        Lrclib,
        Amll,
        Netease,
        Qq,
        Kugou,
        Embedded,
        User,
        Model,
    }
}
model! {
    pub enum SectionKind {
        Intro,
        Verse,
        PreChorus,
        Chorus,
        Bridge,
        Solo,
        Outro,
        Other,
    }
}
model! {
    /// Singing parts. `All` is unison. Lyrics files only use A-D; a relay has at most 8 people,
    /// using up to H.
    #[derive(Default, PartialOrd, Ord)]
    pub enum Part {
        #[default]
        A,
        B,
        C,
        D,
        E,
        F,
        G,
        H,
        All,
    }
}
impl Part {
    /// One per person, in the order of joining.
    pub const EACH: [Self; 8] =
        [Self::A, Self::B, Self::C, Self::D, Self::E, Self::F, Self::G, Self::H];
}

model! {
    pub struct SourceRef {
        pub platform: Platform,
        pub url: Option<String>,
        pub external_id: Option<String>,
        pub uploader: Option<String>,
    }
}
impl SourceRef {
    /// For other people and their computers. Which music servers someone has is their own
    /// business, and versions before 0.3.2 cannot read songs with these platforms.
    pub fn shared(self) -> Self {
        if self.platform.is_music_server() {
            Self { platform: Platform::Local, url: None, external_id: None, uploader: None }
        } else {
            self
        }
    }
}
model! {
    pub struct Section {
        pub kind: SectionKind,
        pub start_ms: u32,
        pub end_ms: u32,
    }
}
model! {
    /// MIDI pitch. `p10`/`p90` is the range it is in most of the time, used to suggest a Key.
    pub struct VocalRange {
        pub low: f32,
        pub high: f32,
        pub p10: f32,
        pub p90: f32,
    }
}
model! {
    /// The reasons for the difficulty, each 0-1, higher is harder.
    #[derive(Default)]
    pub struct DifficultyParts {
        /// Vocal range.
        pub range: f32,
        /// Leaps.
        pub leaps: f32,
        /// Speed.
        pub speed: f32,
        /// Runs.
        pub runs: f32,
        /// Long notes.
        pub long_notes: f32,
        /// Melody recognition is not confident enough; the UI should mark it as "estimated".
        pub estimated: bool,
    }
}
model! {
    /// Which parts are complete. It can be sung once separation is done, and the rest is filled in
    /// over time.
    #[derive(Default)]
    pub struct Readiness {
        pub playable: bool,
        pub stems: bool,
        pub lyrics: bool,
        pub timing: bool,
        pub melody: bool,
        pub video: bool,
    }
}
model! {
    /// 0-1. Below 0.8 the UI should prompt for a check.
    #[derive(Default)]
    pub struct ChartQuality {
        pub lyrics: f32,
        pub timing: f32,
        pub melody: f32,
        pub origin: LyricOrigin,
        pub needs_review: bool,
        /// Number of unresolved lyric conflicts.
        pub conflicts: u32,
    }
}
model! {
    pub struct Asset {
        /// Relative to the song package folder.
        pub path: String,
        pub mime: String,
        pub bytes: f64,
        /// Applying it makes the volume of all songs consistent.
        pub gain_db: f32,
    }
}
model! {
    pub struct Song {
        pub id: Id,
        pub title: String,
        /// Reading used for sorting and search (kana, pinyin and so on, may be empty).
        pub title_reading: Option<String>,
        pub artist: String,
        pub artist_reading: Option<String>,
        pub album: Option<String>,
        pub year: Option<u16>,
        pub lang: Lang,
        pub duration_ms: u32,
        pub bpm: Option<f32>,
        /// E.g. "C#m".
        pub musical_key: Option<String>,
        pub tags: Vec<String>,
        pub source: SourceRef,
        pub stems: BTreeMap<String, Asset>,
        pub video: Option<Asset>,
        pub cover: Option<Asset>,
        /// Dominant color of the cover, "#rrggbb".
        pub color: Option<String>,
        /// Preview start point, usually the chorus.
        pub preview_ms: u32,
        pub sections: Vec<Section>,
        pub range: Option<VocalRange>,
        /// 1-10. Estimated from range, leaps and speed.
        pub difficulty: Option<f32>,
        /// The reasons for the difficulty. Songs imported earlier or with a manually changed
        /// difficulty have none.
        #[serde(default)]
        pub difficulty_parts: Option<DifficultyParts>,
        /// Melody contour: the whole song is split into 64 sections with one character each.
        /// `0`-`z` (base 36) is the position of the section's median pitch between the lowest and
        /// highest notes of the song, and `.` means no note. null when there is no melody.
        #[serde(default)]
        pub contour: Option<String>,
        /// Number of parts, 1 is solo.
        pub parts: u8,
        pub readiness: Readiness,
        pub quality: ChartQuality,
        pub added_at: UnixMs,
        pub added_by: Option<Id>,
        pub play_count: u32,
        pub last_played_at: Option<UnixMs>,
        /// Simple songs have only the music, video and lyrics, with no separation, pitch or
        /// scoring.
        #[serde(default)]
        pub mode: ImportMode,
        /// One-time request: not shown in the library, removed after it has been sung.
        #[serde(default)]
        pub temporary: bool,
        /// The person importing has checked the title, artist and lyrics. Unconfirmed songs do not
        /// appear in the library, search or shuffle. Older songs, one-time requests and songs
        /// imported from `.kara` are all true.
        #[serde(default = "yes")]
        pub confirmed: bool,
        /// Stored on the song library host and not yet downloaded to this machine. It is downloaded
        /// first when requested.
        #[serde(default)]
        pub away: bool,
        /// Whether the user says this song is a duet between two people. null lets the program
        /// decide. A change takes effect only after rerunning `align` and `melody`.
        #[serde(default)]
        pub duet: Option<bool>,
        /// It looks like a duet, but the model that can separate the two is missing: the model id.
        /// It is processed without it anyway; after installing it, rerun `align` and `melody`.
        #[serde(default)]
        pub duet_model: Option<String>,
        /// The stage does not show lyrics, e.g. because the video has its own subtitles. The lyrics
        /// are still there and can be restored at any time.
        #[serde(default)]
        pub hide_lyrics: bool,
    }
}
fn yes() -> bool {
    true
}

model! {
    /// The smallest unit of coloring: one character for Chinese, Japanese and Korean, and one
    /// syllable or word for alphabetic scripts.
    pub struct Token {
        pub text: String,
        pub start_ms: u32,
        pub end_ms: u32,
        /// Kana, Zhuyin, Pinyin or Jyutping.
        pub ruby: Option<String>,
        pub roman: Option<String>,
        pub confidence: f32,
    }
}
model! {
    pub struct Line {
        pub id: Id,
        pub start_ms: u32,
        pub end_ms: u32,
        pub part: Part,
        /// Backing vocals or spoken asides, not scored.
        pub background: bool,
        /// Spoken or rapped rather than sung: only whether it keeps the rhythm is judged, not the
        /// pitch. null means not decided yet and is treated as sung.
        #[serde(default)]
        pub spoken: Option<bool>,
        pub tokens: Vec<Token>,
        /// Language code → translation, e.g. "zh-Hant".
        pub translations: BTreeMap<String, String>,
        pub origin: LyricOrigin,
        pub confidence: f32,
    }
}
model! {
    pub struct Note {
        pub start_ms: u32,
        pub end_ms: u32,
        /// May include fractions.
        pub midi: f32,
        pub part: Part,
        /// The corresponding character: `lines[line].tokens[token]`.
        pub line: Option<u32>,
        pub token: Option<u32>,
        pub confidence: f32,
    }
}
model! {
    /// The chart.json in the song package.
    pub struct Chart {
        pub version: u32,
        pub song_id: Id,
        pub lines: Vec<Line>,
        pub notes: Vec<Note>,
        /// Overall shift fine-tuned by the user; the original values from before applying it are
        /// unchanged.
        pub offset_ms: i32,
        pub beats_ms: Vec<u32>,
        /// The first beat of each measure. Empty for songs imported earlier or whose beats the host
        /// estimated itself.
        #[serde(default)]
        pub downbeats_ms: Vec<u32>,
    }
}
model! {
    /// Beats used by the song selection screen to follow the rhythm, in the time of the original
    /// song, without `offset_ms`.
    #[derive(Default)]
    pub struct Beats {
        pub beats_ms: Vec<u32>,
        pub downbeats_ms: Vec<u32>,
    }
}
model! {
    /// The f0.json in the song package. `cents[i]` = MIDI×100, 0 means no vocals.
    pub struct F0Track {
        pub hop_ms: f32,
        pub cents: Vec<u16>,
        pub rms_db: Vec<i8>,
    }
}
model! {
    /// A place where the lyrics source differs from what the model heard.
    pub struct LyricConflict {
        pub id: Id,
        pub line_id: Id,
        pub start_ms: u32,
        pub end_ms: u32,
        pub source_text: String,
        pub heard_text: String,
        pub use_heard: bool,
        pub confidence: f32,
        pub resolved: bool,
    }
}
impl Line {
    pub fn is_spoken(&self) -> bool {
        self.spoken == Some(true)
    }
}
impl Chart {
    /// In lines sung together in a duet, each part has its own notes. Keep only the part with the
    /// most notes in each line, so that one person can sing the whole song.
    pub fn one_voice(&mut self) {
        let mut sung: std::collections::BTreeMap<(u32, Part), u64> = Default::default();
        for n in &self.notes {
            if let Some(l) = n.line {
                *sung.entry((l, n.part)).or_default() += n.end_ms.saturating_sub(n.start_ms) as u64;
            }
        }
        let mut main: std::collections::BTreeMap<u32, (Part, u64)> = Default::default();
        for ((l, p), ms) in sung {
            let m = main.entry(l).or_insert((p, ms));
            if ms > m.1 {
                *m = (p, ms);
            }
        }
        self.notes.retain(|n| n.line.is_none_or(|l| main.get(&l).is_none_or(|m| m.0 == n.part)));
    }
    /// Whether each note has lyrics to sing. Passages without lyrics are often vocals chopped up
    /// and used as an instrument, and singing along makes no sense. When the whole song has no
    /// lyrics, or some lines are not aligned yet, it cannot be told, so all count as having them.
    pub fn has_words(&self) -> impl Fn(&Note) -> bool + '_ {
        let mut main = self.lines.iter().filter(|l| !l.background).peekable();
        let known = main.peek().is_some() && main.all(|l| l.end_ms > l.start_ms);
        move |n| {
            !known
                || n.line.is_some()
                || self.lines.iter().any(|l| n.start_ms < l.end_ms && l.start_ms < n.end_ms)
        }
    }
    /// The notes that must be sung on pitch: without backing vocals and spoken lines, and without
    /// places that have no lyrics.
    pub fn sung_notes(&self) -> impl Iterator<Item = &Note> {
        let words = self.has_words();
        self.notes.iter().filter(move |n| {
            words(n)
                && n.line
                    .and_then(|l| self.lines.get(l as usize))
                    .is_none_or(|l| !l.background && !l.is_spoken())
        })
    }
}
impl StemKind {
    pub fn key(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Instrumental => "instrumental",
            Self::Vocals => "vocals",
            Self::Lead => "lead",
            Self::Backing => "backing",
            Self::Male => "male",
            Self::Female => "female",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_from_other_versions_stay_readable() {
        let read = |p: &str| {
            serde_json::from_str::<SourceRef>(&format!(
                r#"{{"platform":"{p}","url":null,"external_id":"x","uploader":null}}"#
            ))
            .unwrap()
            .platform
        };
        for (text, want) in [
            ("youtube", Platform::Youtube),
            ("bilibili", Platform::Bilibili),
            ("local", Platform::Local),
            ("other", Platform::Other),
            ("jellyfin", Platform::Jellyfin),
            ("subsonic", Platform::Subsonic),
            ("plex", Platform::Plex),
            ("a_site_from_the_future", Platform::Other),
        ] {
            assert_eq!(read(text), want, "{text}");
        }
        assert_eq!(serde_json::to_string(&Platform::Subsonic).unwrap(), r#""subsonic""#);
        assert_eq!(serde_json::to_string(&Platform::Other).unwrap(), r#""other""#);
    }
}
