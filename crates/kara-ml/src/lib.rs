//! ML engines, model store and GPU gate. See README.md.

mod crt;
mod embedded;
mod engine;
mod error;
mod gate;
mod hardware;
mod heard;
pub mod models;
pub mod native;
mod process;
mod router;
pub mod titles;
mod tools;
pub mod worker;

pub use crt::crt_missing;
pub use engine::*;
pub use error::{MlError, Result, is_disk_full};
pub use gate::{GateConfig, GpuGate, GpuPermit, SystemVram, VramProbe};
pub use hardware::{detect_hardware, disk_free_bytes, query_gpus, recommend_tier, supports_links};
pub use models::ModelStore;
pub use router::Router;
pub use titles::{TitleAnswer, TitleQuestion, TitleReader};
pub use tools::{StaticTools, ToolProvider};

pub(crate) fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}
