//! Skin：疊在使用者自己的外觀設定上面的一層。關掉以後，原本的設定完全不變。
use crate::{Id, LyricLayout, PitchStyle, SongRow, UnixMs};

model! {
    /// skin 裡可以分別關掉的部分。關掉的部分用使用者自己的設定。
    pub enum SkinPart {
        /// 評級圖。
        Ranks,
        /// PERFECT、GREAT、GOOD 的圖。
        Judges,
        /// 舞台的背景圖。
        StageBackgrounds,
        /// 歌曲列表的背景圖。
        ListBackground,
        LyricFont,
        Sounds,
        /// 主題色、圓角與玻璃。
        Colors,
        SongRow,
        /// 歌詞的排版與顏色。
        Lyrics,
        /// 音高線的樣式與顏色。
        Pitch,
        Css,
    }
}
model! {
    /// 選用哪個 skin。`id` 是 null 時用內建的外觀。
    #[derive(Default)]
    #[serde(default)]
    pub struct SkinChoice {
        pub id: Option<Id>,
        /** 關掉的部分 */
        pub off: Vec<SkinPart>,
    }
}
model! {
    /// 歌詞。沒寫的欄位用使用者自己的設定。
    #[derive(Default)]
    #[serde(default)]
    pub struct SkinLyrics {
        pub layout: Option<LyricLayout>,
        pub scale: Option<f32>,
        /// 外框粗細，0–20。
        pub outline: Option<f32>,
        pub outline_color: Option<String>,
        /// 還沒唱的字。
        pub unsung: Option<String>,
        /// 還沒唱的字的不透明度，0–1。
        pub idle_opacity: Option<f32>,
        /// 唱過的字。沒寫時是演唱者的顏色。
        pub sung: Option<String>,
        /// 字後面的陰影。
        pub shadow: Option<bool>,
    }
}
model! {
    /// 音高線。沒寫的欄位用使用者自己的設定。
    #[derive(Default)]
    #[serde(default)]
    pub struct SkinPitch {
        pub style: Option<PitchStyle>,
        /// 還沒唱到的音符。
        pub note: Option<String>,
        /// 音符粗細的倍數，0.4–2.5。
        pub note_width: Option<f32>,
        /// 歌聲的線。沒寫時是演唱者的顏色。
        pub trail: Option<String>,
        /// 歌聲的線粗細的倍數，0.4–2.5。
        pub trail_width: Option<f32>,
        /// 唱對時的光點。
        pub glow: Option<bool>,
        /// 判定文字的顏色。有判定圖時用圖。
        pub perfect: Option<String>,
        pub great: Option<String>,
        pub good: Option<String>,
    }
}
model! {
    #[derive(Default)]
    #[serde(default)]
    pub struct SkinTheme {
        /// 各分部顏色 [A, B, C, D, 齊唱]，和 `ThemePrefs.colors` 相同。
        pub colors: Option<Vec<String>>,
        pub radius_px: Option<f32>,
        pub glass_opacity: Option<f32>,
        pub glass_blur_px: Option<f32>,
        /// 內建的歌詞字型。skin 有自己的字型檔時用檔案。
        pub font: Option<String>,
        pub song_row: Option<SongRow>,
        pub lyrics: SkinLyrics,
        pub pitch: SkinPitch,
    }
}
model! {
    pub struct SkinFile {
        /// 資料夾與檔名，例如 `ranks/s.png`。
        pub path: String,
        pub bytes: f64,
        /// 圖片的大小。
        pub width: Option<u32>,
        pub height: Option<u32>,
        /// 音效的長度。
        pub duration_ms: Option<f64>,
    }
}
model! {
    pub struct Skin {
        pub id: Id,
        pub name: String,
        pub author: String,
        /// 作者自己寫的版本。
        pub version: String,
        pub theme: SkinTheme,
        pub files: Vec<SkinFile>,
        /// 有沒有 `style.css`。
        pub css: bool,
        /// 所有檔案合計。
        pub bytes: f64,
        /// 每次修改都會變，是檔案網址的一部分：`/api/v1/skins/{id}/at/{rev}/{path}`。
        pub rev: String,
        pub updated_at: UnixMs,
    }
}
model! {
    pub struct Skins {
        /** 這台主機的舞台用哪個 */
        pub active: SkinChoice,
        pub items: Vec<Skin>,
    }
}
model! {
    /// `style.css` 不接受的寫法。
    pub enum CssRule {
        /// 括號、引號或註解沒有結束。
        Unbalanced,
        /// 不支援的 @ 規則。
        AtRule,
        /// 不支援的函式。
        Function,
        /// 網址只能是 skin 裡的檔案。
        Url,
        /// skin 裡沒有這個檔案。
        Missing,
        /// 字型名稱要以 `skin-` 開頭。
        FontName,
        /// 對話框與通知用的變數，不能改。
        Reserved,
        /// 檔案太大。
        TooLarge,
    }
}
model! {
    pub struct CssProblem {
        pub line: u32,
        pub column: u32,
        pub rule: CssRule,
        /** 有問題的那一小段 */
        pub text: String,
    }
}
