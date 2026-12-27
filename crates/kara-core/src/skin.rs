//! Skin: a layer on top of the user's own appearance settings. Turning it off leaves the original
//! settings completely unchanged.
use crate::{Id, LyricLayout, PitchStyle, SongRow, UnixMs};

model! {
    /// The parts of a skin that can be turned off separately. A part turned off uses the user's own
    /// settings.
    pub enum SkinPart {
        /// Rank images.
        Ranks,
        /// The PERFECT, GREAT and GOOD images.
        Judges,
        /// Stage background images.
        StageBackgrounds,
        /// Background image of the song list.
        ListBackground,
        LyricFont,
        Sounds,
        /// Theme colors, corner radius and glass.
        Colors,
        SongRow,
        /// Lyric layout and colors.
        Lyrics,
        /// Style and colors of the pitch guide.
        Pitch,
        Css,
    }
}
model! {
    /// Which skin is selected. When `id` is null, the built-in appearance is used.
    #[derive(Default)]
    #[serde(default)]
    pub struct SkinChoice {
        pub id: Option<Id>,
        /** The parts turned off. */
        pub off: Vec<SkinPart>,
    }
}
model! {
    /// Lyrics. Fields not written use the user's own settings.
    #[derive(Default)]
    #[serde(default)]
    pub struct SkinLyrics {
        pub layout: Option<LyricLayout>,
        pub scale: Option<f32>,
        /// Outline thickness, 0-20.
        pub outline: Option<f32>,
        pub outline_color: Option<String>,
        /// Characters not sung yet.
        pub unsung: Option<String>,
        /// Opacity of characters not sung yet, 0-1.
        pub idle_opacity: Option<f32>,
        /// Characters already sung. When not written, the singer's color.
        pub sung: Option<String>,
        /// Shadow behind the characters.
        pub shadow: Option<bool>,
    }
}
model! {
    /// Pitch guide. Fields not written use the user's own settings.
    #[derive(Default)]
    #[serde(default)]
    pub struct SkinPitch {
        pub style: Option<PitchStyle>,
        /// Notes not reached yet.
        pub note: Option<String>,
        /// Multiplier of note thickness, 0.4-2.5.
        pub note_width: Option<f32>,
        /// The voice line. When not written, the singer's color.
        pub trail: Option<String>,
        /// Multiplier of voice line thickness, 0.4-2.5.
        pub trail_width: Option<f32>,
        /// The light dot when singing on pitch.
        pub glow: Option<bool>,
        /// Color of the judgement text. The judgement image is used when there is one.
        pub perfect: Option<String>,
        pub great: Option<String>,
        pub good: Option<String>,
    }
}
model! {
    #[derive(Default)]
    #[serde(default)]
    pub struct SkinTheme {
        /// Colors of the parts [A, B, C, D, unison], same as `ThemePrefs.colors`.
        pub colors: Option<Vec<String>>,
        pub radius_px: Option<f32>,
        pub glass_opacity: Option<f32>,
        pub glass_blur_px: Option<f32>,
        /// Built-in lyric font. When the skin has its own font file, the file is used.
        pub font: Option<String>,
        pub song_row: Option<SongRow>,
        pub lyrics: SkinLyrics,
        pub pitch: SkinPitch,
    }
}
model! {
    pub struct SkinFile {
        /// Folder and file name, e.g. `ranks/s.png`.
        pub path: String,
        pub bytes: f64,
        /// Image size.
        pub width: Option<u32>,
        pub height: Option<u32>,
        /// Length of the sound effect.
        pub duration_ms: Option<f64>,
    }
}
model! {
    pub struct Skin {
        pub id: Id,
        pub name: String,
        pub author: String,
        /// Version written by the author.
        pub version: String,
        pub theme: SkinTheme,
        pub files: Vec<SkinFile>,
        /// Whether there is a `style.css`.
        pub css: bool,
        /// Total of all files.
        pub bytes: f64,
        /// Changes on every modification and is part of the file URL:
        /// `/api/v1/skins/{id}/at/{rev}/{path}`.
        pub rev: String,
        pub updated_at: UnixMs,
    }
}
model! {
    pub struct Skins {
        /** Which one the stage of this host uses. */
        pub active: SkinChoice,
        pub items: Vec<Skin>,
    }
}
model! {
    /// Constructs not accepted in `style.css`.
    pub enum CssRule {
        /// A bracket, quote or comment is not closed.
        Unbalanced,
        /// Unsupported @ rule.
        AtRule,
        /// Unsupported function.
        Function,
        /// URLs may only point to files in the skin.
        Url,
        /// The skin does not contain this file.
        Missing,
        /// Font names must start with `skin-`.
        FontName,
        /// Variables used by dialogs and notifications, which cannot be changed.
        Reserved,
        /// The file is too large.
        TooLarge,
    }
}
model! {
    pub struct CssProblem {
        pub line: u32,
        pub column: u32,
        pub rule: CssRule,
        /** The small piece that has the problem. */
        pub text: String,
    }
}
