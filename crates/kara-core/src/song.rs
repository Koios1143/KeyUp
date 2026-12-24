use crate::{Id, UnixMs, ImportMode};
use std::collections::BTreeMap;

model! {
    #[derive(Default)]
    pub enum Lang { #[default] Unknown, Zh, Yue, Nan, Ja, En, Ko, Other }
}
model! { pub enum Platform { Youtube, Bilibili, Local, Other } }
model! { pub enum StemKind { Original, Instrumental, Vocals, Lead, Backing } }
model! {
    #[derive(Default)]
    pub enum LyricOrigin { #[default] None, Lrclib, Amll, Netease, Qq, Kugou, Embedded, User, Model }
}
model! { pub enum SectionKind { Intro, Verse, PreChorus, Chorus, Bridge, Solo, Outro, Other } }
model! {
    /// 合唱分部。`All` 是齊唱。
    #[derive(Default)]
    pub enum Part { #[default] A, B, C, D, All }
}

model! {
    pub struct SourceRef {
        pub platform: Platform,
        pub url: Option<String>,
        pub external_id: Option<String>,
        pub uploader: Option<String>,
    }
}
model! { pub struct Section { pub kind: SectionKind, pub start_ms: u32, pub end_ms: u32 } }
model! {
    /// MIDI 音高。`p10`/`p90` 是大部分時間所在的範圍，用來建議 Key。
    pub struct VocalRange { pub low: f32, pub high: f32, pub p10: f32, pub p90: f32 }
}
model! {
    /// 難度的原因，每項 0–1，越高越難。
    #[derive(Default)]
    pub struct DifficultyParts {
        /// 音域。
        pub range: f32,
        /// 跳進。
        pub leaps: f32,
        /// 速度。
        pub speed: f32,
        /// 轉音。
        pub runs: f32,
        /// 長音。
        pub long_notes: f32,
        /// 旋律辨識把握不足，介面應標示「估計」。
        pub estimated: bool,
    }
}
model! {
    /// 哪些部分已完成。分離完就能唱，其餘陸續補上。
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
    /// 0–1。低於 0.8 時介面應提示檢查。
    #[derive(Default)]
    pub struct ChartQuality {
        pub lyrics: f32,
        pub timing: f32,
        pub melody: f32,
        pub origin: LyricOrigin,
        pub needs_review: bool,
        /// 尚未處理的歌詞衝突數。
        pub conflicts: u32,
    }
}
model! {
    pub struct Asset {
        /// 相對於歌曲包資料夾。
        pub path: String,
        pub mime: String,
        pub bytes: f64,
        /// 套用後各歌曲音量一致。
        pub gain_db: f32,
    }
}
model! {
    pub struct Song {
        pub id: Id,
        pub title: String,
        /// 排序與搜尋用讀音（假名、拼音等，可空）。
        pub title_reading: Option<String>,
        pub artist: String,
        pub artist_reading: Option<String>,
        pub album: Option<String>,
        pub year: Option<u16>,
        pub lang: Lang,
        pub duration_ms: u32,
        pub bpm: Option<f32>,
        /// 例如 "C#m"。
        pub musical_key: Option<String>,
        pub tags: Vec<String>,
        pub source: SourceRef,
        pub stems: BTreeMap<String, Asset>,
        pub video: Option<Asset>,
        pub cover: Option<Asset>,
        /// 封面主色 "#rrggbb"。
        pub color: Option<String>,
        /// 試聽起點，通常是副歌。
        pub preview_ms: u32,
        pub sections: Vec<Section>,
        pub range: Option<VocalRange>,
        /// 1–10。由音域、跳音、速度估算。
        pub difficulty: Option<f32>,
        /// 難度的原因。較早匯入或手動改過難度的歌沒有。
        #[serde(default)]
        pub difficulty_parts: Option<DifficultyParts>,
        /// 旋律的輪廓：整首歌分成 64 段，每段一個字。`0`–`z`（36 進位）是這段音高中位數在全曲最低音到最高音之間的位置，`.` 是沒有音。沒有旋律時是 null。
        #[serde(default)]
        pub contour: Option<String>,
        /// 分部數，1 為獨唱。
        pub parts: u8,
        pub readiness: Readiness,
        pub quality: ChartQuality,
        pub added_at: UnixMs,
        pub added_by: Option<Id>,
        pub play_count: u32,
        pub last_played_at: Option<UnixMs>,
        /// Simple 的歌只有音樂、影片、歌詞，沒有分離、音高與評分。
        #[serde(default)]
        pub mode: ImportMode,
        /// 一次性點歌：不出現在曲庫，唱完後清除。
        #[serde(default)]
        pub temporary: bool,
        /// 匯入的人核對過歌名、歌手與歌詞。未確認的歌不出現在曲庫、搜尋與隨機播放。較早的歌、一次性點歌與 `.kara` 匯入的歌都是 true。
        #[serde(default = "yes")]
        pub confirmed: bool,
        /// 存放在歌曲庫主機，這台還沒有下載。點歌時會先下載。
        #[serde(default)]
        pub away: bool,
    }
}
fn yes() -> bool { true }

model! {
    /// 最小上色單位：中日韓為一字，拼音文字為一個音節或單字。
    pub struct Token {
        pub text: String,
        pub start_ms: u32,
        pub end_ms: u32,
        /// 假名、注音、拼音或粵拼。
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
        /// 背景和聲或念白，不評分。
        pub background: bool,
        /// 用說的或饒舌，不是用唱的：只看有沒有跟上節奏，不比音準。null 表示還沒判斷，當作用唱的。
        #[serde(default)]
        pub spoken: Option<bool>,
        pub tokens: Vec<Token>,
        /// 語言代碼 → 翻譯，例如 "zh-Hant"。
        pub translations: BTreeMap<String, String>,
        pub origin: LyricOrigin,
        pub confidence: f32,
    }
}
model! {
    pub struct Note {
        pub start_ms: u32,
        pub end_ms: u32,
        /// 可含小數。
        pub midi: f32,
        pub part: Part,
        /// 對應的字：`lines[line].tokens[token]`。
        pub line: Option<u32>,
        pub token: Option<u32>,
        pub confidence: f32,
    }
}
model! {
    /// 歌曲包內的 chart.json。
    pub struct Chart {
        pub version: u32,
        pub song_id: Id,
        pub lines: Vec<Line>,
        pub notes: Vec<Note>,
        /// 使用者微調的整體位移，已套用前的原值不變。
        pub offset_ms: i32,
        pub beats_ms: Vec<u32>,
        /// 每小節的第一拍。較早匯入，或由主機自己估計拍點的歌是空的。
        #[serde(default)]
        pub downbeats_ms: Vec<u32>,
    }
}
model! {
    /// 選歌畫面跟著節拍用的拍點，以原曲的時間計算，不加 `offset_ms`。
    #[derive(Default)]
    pub struct Beats { pub beats_ms: Vec<u32>, pub downbeats_ms: Vec<u32> }
}
model! {
    /// 歌曲包內的 f0.json。`cents[i]` = MIDI×100，0 表示沒有人聲。
    pub struct F0Track { pub hop_ms: f32, pub cents: Vec<u16>, pub rms_db: Vec<i8> }
}
model! {
    /// 歌詞來源與模型聽到的內容不一致的地方。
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
    pub fn is_spoken(&self) -> bool { self.spoken == Some(true) }
}
impl Chart {
    /// 要唱準的音：不含背景和聲，也不含用說的句子。
    pub fn sung_notes(&self) -> impl Iterator<Item = &Note> {
        self.notes.iter().filter(|n| n.line.and_then(|l| self.lines.get(l as usize)).is_none_or(|l| !l.background && !l.is_spoken()))
    }
}
impl StemKind {
    pub fn key(self) -> &'static str {
        match self { Self::Original => "original", Self::Instrumental => "instrumental", Self::Vocals => "vocals", Self::Lead => "lead", Self::Backing => "backing" }
    }
}
