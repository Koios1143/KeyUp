//! Pitch detection, scoring, bleed cancellation and vocal effects.
//!
//! No threads, files or clocks: everything here also compiles to `wasm32-unknown-unknown`.

mod align;
mod analysis;
mod bleed;
mod ear;
mod fft;
mod pitch;
mod scorer;
mod technique;
mod util;
pub mod voice;

pub use align::{Leak, Leaked, Sung, sung_lag};
pub use analysis::{
    analyze_range, contour, difficulty_parts, estimate_difficulty, suggest_key, transpose_chart,
    transpose_key_name, transpose_notes, transpose_range,
};
pub use bleed::{BleedCanceller, BleedGuard, BleedState};
pub use pitch::{HOP_MS, PitchDetector, RawPitch};
pub use scorer::Scorer;
pub use util::{hz_to_midi, midi_to_hz};
