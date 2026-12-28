//! Native low-latency stage audio: synchronised stems with independent key and speed, several
//! microphones, monitoring, scoring, calibration and recording.
//!
//! ```text
//! decode threads → SongAudio → deck thread ──blocks──▶ playback callback ──taps──▶ analysis thread
//!                                                        ▲                          │      │
//! capture callbacks ───────────microphone rings──────────┘         fill-in level ◀──┘   events, recorder
//! ```
//! The callbacks use ring buffers and atomics only. [`Engine`] owns the devices; [`OfflineEngine`]
//! runs the very same code without any, for tests. [`take`] turns recordings into finished files.

mod analysis;
mod calibrate;
mod control;
mod deck;
mod device;
mod engine;
mod error;
mod events;
mod external;
mod fillin;
mod flac;
mod mic;
mod offline;
mod record;
mod render;
mod shared;
mod source;
mod stretch;
pub mod take;
mod timeline;
#[cfg(windows)]
mod win;

pub use calibrate::{
    Calibration, measure as measure_round_trip, test_signal as calibration_signal,
};
pub use device::{StreamInfo, StreamMode, list_devices};
pub use engine::{Engine, EngineStatus, StageAudio, calibrate};
pub use error::{Error, Result};
pub use events::{AudioEvent, MicLevel, MicResult};
pub use external::{Capture, EXTERNAL_DEVICE, ExternalMic, ExternalStatus};
pub use offline::{OfflineConfig, OfflineEngine};
pub use record::{RecordOptions, Recorded, RecordedVoice};
pub use shared::now_ns as clock_ns;
pub use source::{SongPaths, StemFile};

/// Everything inside the engine runs at this rate.
pub const SAMPLE_RATE: u32 = 48_000;
/// Smallest unit of rendering (1.33 ms).
pub(crate) const QUANTUM: usize = 64;
/// Suggested first level for an external microphone in the speakers.
pub const SPEAKER_DB: f32 = -12.0;
/// Microphones that can be open at the same time.
pub const MAX_MICS: usize = 8;

/// Runs what a device would run in its callback. Tests check that it leaves the heap alone.
pub(crate) fn realtime<T>(f: impl FnOnce() -> T) -> T {
    #[cfg(test)]
    return testing::without_heap(f);
    #[cfg(not(test))]
    f()
}

#[cfg(test)]
pub(crate) mod testing {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;
    thread_local! {
        static USES: Cell<u64> = const { Cell::new(0) };
    }
    struct Counting;
    #[global_allocator]
    static HEAP: Counting = Counting;
    // SAFETY: passes everything on to the system allocator.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            USES.with(|u| u.set(u.get() + 1));
            unsafe { System.alloc(l) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            USES.with(|u| u.set(u.get() + 1));
            unsafe { System.dealloc(p, l) }
        }
    }
    pub fn without_heap<T>(f: impl FnOnce() -> T) -> T {
        let before = USES.with(Cell::get);
        let r = f();
        assert_eq!(USES.with(Cell::get), before, "the callback used the heap");
        r
    }
    pub fn temp_dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("kara-audio-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
}
