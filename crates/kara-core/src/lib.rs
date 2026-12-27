//! 全系統共用的資料格式。所有時間都是毫秒，欄位名稱以 `_ms` 結尾。
//! 修改這裡等於修改 API：同步更新 docs/CONTRACTS.md 並重新產生 TypeScript 型別。

/// 產品名稱只在這裡定義一次（暫名）。
pub const PRODUCT_NAME: &str = "KeyUp";
/// 資料夾、執行檔等用的英文代號。
pub const PRODUCT_SLUG: &str = "karaoke";
/// 歌曲包格式版本。
pub const PACKAGE_VERSION: u32 = 1;

/// 所有對外型別共用的 derive。欄位一律 snake_case。
#[macro_export]
macro_rules! model {
    ($(#[$m:meta])* pub struct $($rest:tt)*) => {
        #[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "../../../web/src/lib/api/types/", optional_fields = nullable))]
        $(#[$m])*
        pub struct $($rest)*
    };
    ($(#[$m:meta])* pub enum $($rest:tt)*) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        #[serde(rename_all = "snake_case")]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "../../../web/src/lib/api/types/"))]
        pub enum $($rest)*
    };
    ($(#[$m:meta])* pub union $($rest:tt)*) => {
        $(#[$m])*
        #[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
        #[serde(tag = "type", rename_all = "snake_case")]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "../../../web/src/lib/api/types/"))]
        pub enum $($rest)*
    };
}

pub mod error;
pub mod fx;
#[cfg(feature = "held")]
pub mod held;
pub mod import;
pub mod link;
pub mod playlist;
pub mod profile;
pub mod protocol;
pub mod relay;
pub mod scene;
pub mod score;
pub mod settings;
pub mod skin;
pub mod song;

pub use error::*;
pub use fx::*;
pub use import::*;
pub use link::*;
pub use playlist::*;
pub use profile::*;
pub use protocol::*;
pub use relay::*;
pub use scene::*;
pub use score::*;
pub use settings::*;
pub use skin::*;
pub use song::*;

/// 識別碼一律是字串（UUID v7），前端不需要解讀內容。
pub type Id = String;
/// Unix 毫秒。
pub type UnixMs = f64;
