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
    /// 介面依代碼顯示建議文字。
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
    /// 每項 0–100。加權：音準45 穩定15 抑揚15 節奏10 長音10 技巧5。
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
    /// 即時音高，每 10–20 ms 一格。t_ms 是扣除延遲後的歌曲時間。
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
        /// 正值偏高。
        pub cents_offset: f32,
        /// 正值偏晚。
        pub timing_ms: f32,
        pub tip: Tip,
    }
}
model! {
    /// 演唱中持續更新。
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
        /// 0–100，含最多 5 分加分但不超過 100。
        pub total: f32,
        pub rank: Rank,
        pub bonus: f32,
        pub breakdown: ScoreBreakdown,
        pub lines: Vec<LineScore>,
        pub techniques: Vec<TechniqueHit>,
        pub max_combo: u32,
        /// 評分涵蓋的比例；中途切歌會小於 1。
        pub coverage: f32,
        pub difficulty: Difficulty,
        /// 每 20 ms 一格的歌聲音高 MIDI×100，0 為沒唱。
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
        /// 錄音檔網址。
        pub recording: Option<String>,
        pub room_id: Option<Id>,
        pub partners: Vec<Id>,
        pub personal_best: bool,
        pub sung_at: UnixMs,
        /// 同一次演唱的人相同。較早的成績沒有。
        #[serde(default)]
        pub take: Option<Id>,
        /// 接力時每一句由誰唱，見 `Relay::plan`。
        #[serde(default)]
        pub relay: Option<String>,
        /// 錄音是沒有伴奏與效果的原聲時，怎麼和歌曲對齊。null 是較早的錄音，伴奏已經混在裡面。
        #[serde(default)]
        pub voice: Option<VoiceMeta>,
    }
}
model! {
    /// 從歌曲的 `at_ms` 起用這個 Key。
    pub struct KeyMark {
        pub at_ms: f64,
        pub key: i8,
    }
}
model! {
    /// 錄音第 t 秒是歌曲的 `t × 1000 × rate` 毫秒。跳段、重唱與暫停都不影響。
    pub struct VoiceMeta {
        pub rate: f32,
        /// 依時間排列，第一個從 0 開始。
        pub keys: Vec<KeyMark>,
        /// 演唱時的麥克風效果。
        #[serde(default)]
        pub fx: Option<VoiceFx>,
    }
}
model! {
    /// 一個人在這次演唱裡的聲音。共用麥克風的人各有一項，用的是同一個檔案。
    pub struct TakeVoice {
        /// 用這份成績的 id 取得聲音。
        pub performance_id: Id,
        pub meta: VoiceMeta,
        /// 只在這些時間出聲（歌曲毫秒）；空的是整首。
        pub windows: Vec<(f64, f64)>,
        /// 讓歌聲和伴奏平衡的建議音量。
        pub gain_db: f32,
    }
}
model! {
    /// 一次演唱的全部內容，用來回放與匯出。
    pub struct Take {
        pub id: Id,
        /// 歌曲已經刪除時是 null，只剩錄音可以聽。
        pub song: Option<Song>,
        /// 不含音高軌跡。
        pub performances: Vec<Performance>,
        pub profiles: Vec<Profile>,
        pub voices: Vec<TakeVoice>,
        /// 輪到的人沒有錄音的時間（歌曲毫秒），可以用原唱補上。
        pub fill: Vec<(f64, f64)>,
    }
}
model! {
    pub struct TakeVoiceMix {
        pub performance_id: Id,
        /// 倍率，1 是原本的音量，0 是靜音。
        pub gain: f32,
        /// 正值讓歌聲晚一點，-500..=500。
        pub delay_ms: f32,
        /// null 沿用演唱時的效果。
        #[serde(default)]
        pub fx: Option<VoiceFx>,
    }
}
model! {
    #[derive(Default)]
    pub enum TakeFormat {
        /** 放進影片 */
        #[default]
        M4a,
        Flac,
    }
}
model! {
    /// 匯出用的混音。音量是倍率。
    pub struct TakeMix {
        pub instrumental: f32,
        /// 原曲的和聲。
        pub backing: f32,
        /// 整首的原唱。
        pub lead: f32,
        /// 沒有錄音的句子用原唱補上。
        pub fill: bool,
        pub voices: Vec<TakeVoiceMix>,
        #[serde(default)]
        pub format: TakeFormat,
        /// 只要這一段（歌曲毫秒），至少一秒；null 是歌曲的開頭與結尾。
        #[serde(default)]
        pub start_ms: Option<f64>,
        #[serde(default)]
        pub end_ms: Option<f64>,
        /// 剪開的兩端淡入與淡出多久，0..=5000，以成品的時間計算。歌曲本來的開頭與結尾不受影響。
        #[serde(default)]
        pub fade_in_ms: f32,
        #[serde(default)]
        pub fade_out_ms: f32,
    }
}
model! {
    /// 從哪裡看出聲音晚了多久。
    pub enum DelayBy {
        /** 麥克風收到的伴奏：只有裝置的延遲，很準 */
        Speaker,
        /** 唱的時間：也包含這個人自己習慣早一點或晚一點唱，差幾十毫秒是正常的 */
        Singing,
    }
}
model! {
    /// 自動對齊的結果。
    pub struct TakeDelay {
        /// 填進 `TakeVoiceMix.delay_ms` 就會對齊。null 是看不出來，或沒有明顯的延遲。
        pub delay_ms: Option<f32>,
        /// 可以直接套用。false 時只能當作建議。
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
