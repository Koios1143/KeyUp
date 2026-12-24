//! "Light" tier without Python: ONNX Runtime on the CPU, everything else in Rust.

pub mod ctc;
pub mod energy;
pub mod notes;

#[cfg(feature = "native")]
mod engine;
#[cfg(feature = "native")]
pub mod ffmpeg;
#[cfg(feature = "native")]
mod models;
#[cfg(feature = "native")]
mod graph;
#[cfg(feature = "native")]
mod stft;

#[cfg(feature = "native")]
pub use engine::NativeEngine;
