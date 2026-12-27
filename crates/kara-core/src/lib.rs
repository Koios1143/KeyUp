//! Data formats shared by the whole system. All times are in milliseconds, with field names ending
//! in `_ms`. Changing this changes the API: update docs/CONTRACTS.md at the same time and
//! regenerate the TypeScript types.

/// The product name is defined only here .
pub const PRODUCT_NAME: &str = "KeyUp";
/// The ASCII identifier used for folders, executables and so on.
pub const PRODUCT_SLUG: &str = "karaoke";
/// Version of the song package format.
pub const PACKAGE_VERSION: u32 = 1;

/// The derives shared by all public types. Fields are always snake_case.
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

/// Identifiers are always strings (UUID v7); the frontend does not need to interpret them.
pub type Id = String;
/// Unix milliseconds.
pub type UnixMs = f64;
