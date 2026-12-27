use crate::{Id, Part, Profile, Song, UnixMs, VoiceFx};

model! {
    #[derive(Default)]
    pub enum Difficulty {
        Easy,
        #[default]
        Normal,
        Hard,
    }
}
model! {
    pub enum Judge {
        Perfect,
        Great,
        Good,
        Miss,
    }
}
model! {
    pub enum Rank {
        SssPlus,
        Sss,
        Ss,
        S,
        Aaa,
        Aa,
        A,
        B,
        C,
        D,
    }
}
model! {
    /// The UI shows the advice text according to the code.
    pub enum Tip {
        Accurate,
        Flat,
        Sharp,
        LateStart,
        EarlyStart,
        SlowSlide,
        DroppedTail,
        Unstable,
        ShortNote,
        TooQuiet,
        NotSung,
    }
}
model! {
    pub enum Technique {
        Vibrato,
        Scoop,
        Fall,
        Kobushi,
        Hold,
    }
}

model! {
    /// Each item 0-100. Weights: pitch 45, stability 15, expression 15, rhythm 10, long notes 10,
    /// technique 5.
    #[derive(Default)]
    pub struct ScoreBreakdown {
        pub pitch: f32,
        pub stability: f32,
        pub expression: f32,
        pub rhythm: f32,
        pub long_tone: f32,
        pub technique: f32,
    }
}
model! {
    /// Live pitch, one frame every 10-20 ms. t_ms is the song time with latency subtracted.
    pub struct PitchFrame {
        pub t_ms: f64,
        pub midi: Option<f32>,
        pub confidence: f32,
        pub rms_db: f32,
    }
}
model! {
    pub struct TechniqueHit {
        pub kind: Technique,
        pub start_ms: u32,
        pub end_ms: u32,
    }
}
model! {
    pub struct LineScore {
        pub line_id: Id,
        pub score: f32,
        pub judge: Judge,
        /// Positive values are sharp.
        pub cents_offset: f32,
        /// Positive values are late.
        pub timing_ms: f32,
        pub tip: Tip,
    }
}
model! {
    /// Updated continuously while singing.
    pub struct LiveScore {
        pub part: Part,
        pub total: f32,
        pub combo: u32,
        pub last_line: Option<LineScore>,
        pub techniques: Vec<TechniqueHit>,
    }
}
model! {
    pub struct ScoreResult {
        /// 0-100, including up to 5 bonus points but never above 100.
        pub total: f32,
        pub rank: Rank,
        pub bonus: f32,
        pub breakdown: ScoreBreakdown,
        pub lines: Vec<LineScore>,
        pub techniques: Vec<TechniqueHit>,
        pub max_combo: u32,
        /// Fraction covered by scoring; below 1 when the song is skipped midway.
        pub coverage: f32,
        pub difficulty: Difficulty,
        /// Voice pitch as MIDI×100, one frame every 20 ms, 0 for not singing.
        pub trace_hop_ms: f32,
        pub trace: Vec<u16>,
    }
}
model! {
    pub struct Performance {
        pub id: Id,
        pub song_id: Id,
        pub song_title: String,
        pub song_artist: String,
        pub profile_id: Option<Id>,
        pub part: Part,
        pub key: i8,
        pub rate: f32,
        pub score: Option<ScoreResult>,
        /// URL of the recording file.
        pub recording: Option<String>,
        pub room_id: Option<Id>,
        pub partners: Vec<Id>,
        pub personal_best: bool,
        pub sung_at: UnixMs,
        /// The same for people in the same performance. Older scores do not have it.
        #[serde(default)]
        pub take: Option<Id>,
        /// Who sang each line in a relay, see `Relay::plan`.
        #[serde(default)]
        pub relay: Option<String>,
        /// How to align with the song when the recording is the dry voice without backing track and
        /// effects. null is an older recording with the backing track already mixed in.
        #[serde(default)]
        pub voice: Option<VoiceMeta>,
    }
}
model! {
    /// This Key is used from `at_ms` of the song.
    pub struct KeyMark {
        pub at_ms: f64,
        pub key: i8,
    }
}
model! {
    /// Second t of the recording is millisecond `t × 1000 × rate` of the song. Jumping between
    /// sections, singing again and pausing do not affect this.
    pub struct VoiceMeta {
        pub rate: f32,
        /// In time order, the first starting at 0.
        pub keys: Vec<KeyMark>,
        /// Microphone effects during the performance.
        #[serde(default)]
        pub fx: Option<VoiceFx>,
    }
}
model! {
    /// One person's voice in this performance. People sharing a microphone each have an entry,
    /// using the same file.
    pub struct TakeVoice {
        /// Get the sound with the id of this score.
        pub performance_id: Id,
        pub meta: VoiceMeta,
        /// Audible only during these times (song milliseconds); empty means the whole song.
        pub windows: Vec<(f64, f64)>,
        /// Suggested volume to balance the voice against the backing track.
        pub gain_db: f32,
    }
}
model! {
    /// The entire content of one performance, used for playback and export.
    pub struct Take {
        pub id: Id,
        /// null when the song has been deleted and only the recording is left to listen to.
        pub song: Option<Song>,
        /// Without pitch traces.
        pub performances: Vec<Performance>,
        pub profiles: Vec<Profile>,
        pub voices: Vec<TakeVoice>,
        /// Times (song milliseconds) when the person whose turn it is has no recording; the
        /// original vocals can fill them.
        pub fill: Vec<(f64, f64)>,
    }
}
model! {
    pub struct TakeVoiceMix {
        pub performance_id: Id,
        /// Multiplier, 1 is the original volume, 0 is mute.
        pub gain: f32,
        /// Positive values make the voice later, -500..=500.
        pub delay_ms: f32,
        /// null keeps the effects used during the performance.
        #[serde(default)]
        pub fx: Option<VoiceFx>,
    }
}
model! {
    #[derive(Default)]
    pub enum TakeFormat {
        /** Put into the video. */
        #[default]
        M4a,
        Flac,
    }
}
model! {
    /// The mix used for export. Volumes are multipliers.
    pub struct TakeMix {
        pub instrumental: f32,
        /// The backing vocals of the original.
        pub backing: f32,
        /// The original lead vocals for the whole song.
        pub lead: f32,
        /// Fill lines that have no recording with the original vocals.
        pub fill: bool,
        pub voices: Vec<TakeVoiceMix>,
        #[serde(default)]
        pub format: TakeFormat,
        /// Only this range (song milliseconds), at least one second; null is from the start to the
        /// end of the song.
        #[serde(default)]
        pub start_ms: Option<f64>,
        #[serde(default)]
        pub end_ms: Option<f64>,
        /// How long the two cut ends fade in and out, 0..=5000, measured in the time of the output.
        /// The song's own start and end are not affected.
        #[serde(default)]
        pub fade_in_ms: f32,
        #[serde(default)]
        pub fade_out_ms: f32,
    }
}
model! {
    /// Where the lateness of the sound is measured from.
    pub enum DelayBy {
        /**
         * The backing track picked up by the microphone: only the device latency, very accurate.
         */
        Speaker,
        /**
         * The timing of the singing: also includes the person's own habit of singing slightly early
         * or late, so a difference of a few tens of milliseconds is normal.
         */
        Singing,
    }
}
model! {
    /// The result of automatic alignment.
    pub struct TakeDelay {
        /// Putting this into `TakeVoiceMix.delay_ms` aligns it. null means it cannot be determined,
        /// or there is no noticeable delay.
        pub delay_ms: Option<f32>,
        /// Can be applied directly. When false it is only a suggestion.
        pub sure: bool,
        pub by: Option<DelayBy>,
    }
}

impl Rank {
    pub fn from_total(t: f32) -> Self {
        match t {
            t if t >= 98.0 => Self::SssPlus,
            t if t >= 95.0 => Self::Sss,
            t if t >= 92.0 => Self::Ss,
            t if t >= 88.0 => Self::S,
            t if t >= 84.0 => Self::Aaa,
            t if t >= 80.0 => Self::Aa,
            t if t >= 75.0 => Self::A,
            t if t >= 65.0 => Self::B,
            t if t >= 50.0 => Self::C,
            _ => Self::D,
        }
    }
}
impl Judge {
    pub fn from_score(s: f32) -> Self {
        if s >= 85.0 {
            Self::Perfect
        } else if s >= 70.0 {
            Self::Great
        } else if s >= 50.0 {
            Self::Good
        } else {
            Self::Miss
        }
    }
}
impl ScoreBreakdown {
    pub fn weighted(&self) -> f32 {
        self.pitch * 0.45
            + self.stability * 0.15
            + self.expression * 0.15
            + self.rhythm * 0.10
            + self.long_tone * 0.10
            + self.technique * 0.05
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weights_sum_to_one() {
        let b = ScoreBreakdown {
            pitch: 100.,
            stability: 100.,
            expression: 100.,
            rhythm: 100.,
            long_tone: 100.,
            technique: 100.,
        };
        assert!((b.weighted() - 100.0).abs() < 1e-3);
        assert_eq!(Rank::from_total(100.0), Rank::SssPlus);
    }
}
