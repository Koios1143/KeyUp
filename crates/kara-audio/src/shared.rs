//! State shared between the real-time callback and the other threads. Atomics only.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering::*, fence};
use std::time::Instant;

/// Nanoseconds on a process-wide monotonic clock.
pub fn now_ns() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    // Offset so that "now minus latency" can never underflow.
    EPOCH.get_or_init(Instant::now).elapsed().as_nanos() as u64 + 10_000_000_000
}

#[derive(Default)]
pub struct AtomicF32(AtomicU32);
impl AtomicF32 {
    pub fn new(v: f32) -> Self {
        Self(AtomicU32::new(v.to_bits()))
    }
    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Relaxed))
    }
    pub fn set(&self, v: f32) {
        self.0.store(v.to_bits(), Relaxed)
    }
}
/// Wait-free for the single writer; readers retry a torn slot.
pub struct SeqCell<const N: usize> {
    seq: AtomicU64,
    data: [AtomicU64; N],
}
impl<const N: usize> Default for SeqCell<N> {
    fn default() -> Self {
        Self { seq: AtomicU64::new(0), data: std::array::from_fn(|_| AtomicU64::new(0)) }
    }
}
impl<const N: usize> SeqCell<N> {
    pub fn write(&self, v: [u64; N]) {
        let s = self.seq.load(Relaxed);
        self.seq.store(s + 1, Relaxed);
        fence(Release);
        for (d, v) in self.data.iter().zip(v) {
            d.store(v, Relaxed);
        }
        self.seq.store(s + 2, Release);
    }
    /// `None` if the writer was active on every attempt.
    pub fn read(&self) -> Option<[u64; N]> {
        for _ in 0..8 {
            let a = self.seq.load(Acquire);
            if a & 1 == 0 {
                let v = std::array::from_fn(|i| self.data[i].load(Relaxed));
                fence(Acquire);
                if self.seq.load(Relaxed) == a {
                    return Some(v);
                }
            }
            std::hint::spin_loop();
        }
        None
    }
}

const ANCHORS: usize = 512;

/// Maps wall-clock time to the song position leaving the speaker at that time.
///
/// The callback adds one anchor per rendered quantum, stamped with the time it will be *heard*, so
/// output latency, loop jumps and seeks are all accounted for without the reader knowing about
/// them.
pub struct PositionClock {
    slots: Box<[SeqCell<3>]>,
    count: AtomicU64,
}
impl Default for PositionClock {
    fn default() -> Self {
        Self { slots: (0..ANCHORS).map(|_| SeqCell::default()).collect(), count: AtomicU64::new(0) }
    }
}
impl PositionClock {
    /// `speed` is song milliseconds per real millisecond, 0 while paused.
    pub fn push(&self, heard_at_ns: u64, pos_ms: f64, speed: f64) {
        let n = self.count.load(Relaxed);
        self.slots[n as usize % ANCHORS].write([heard_at_ns, pos_ms.to_bits(), speed.to_bits()]);
        self.count.store(n + 1, Release);
    }
    pub fn at(&self, now: u64) -> Option<f64> {
        let n = self.count.load(Acquire);
        let mut oldest = None;
        for i in 0..n.min(ANCHORS as u64 - 1) {
            let Some([t, p, s]) = self.slots[(n - 1 - i) as usize % ANCHORS].read() else {
                continue;
            };
            let (p, s) = (f64::from_bits(p), f64::from_bits(s));
            if t <= now {
                // Bounded, so that a dead stream does not look like a playing one.
                return Some(p + ((now - t) as f64 / 1e6).min(100.0) * s);
            }
            oldest = Some(p);
        }
        oldest
    }
}

pub const MONITOR_OFF: u8 = 0;
pub const MONITOR_WET: u8 = 1;
pub const MONITOR_FULL: u8 = 2;

pub const GUARD_OFF: u8 = 0;
pub const GUARD_ON: u8 = 1;
/// Whenever a voice is played by loudspeakers.
pub const GUARD_AUTO: u8 = 2;

pub struct Shared {
    pub playing: AtomicBool,
    /// Blocks from an older generation are discarded by the callback.
    pub generation: AtomicU32,
    pub gain: [AtomicF32; 3],
    /// Lead vocal level used when filling in, and how far to move towards it (0–1).
    pub fill_level: AtomicF32,
    pub fill: AtomicF32,
    pub mic_gain: AtomicF32,
    pub master: AtomicF32,
    /// Transposition in semitones, for effects that follow the song.
    pub key: AtomicF32,
    pub monitor: AtomicU8,
    /// Feedback protection, and whether the output is worn on the head.
    pub guard: AtomicU8,
    pub headphones: AtomicBool,
    pub clock: PositionClock,
    /// Where the callback is reading: (generation, virtual frame, song ms).
    pub head: SeqCell<3>,
    /// Generation whose end has been rendered.
    pub ended: AtomicU32,
    pub ended_at_ns: AtomicU64,
    pub underruns: AtomicU64,
    pub mic_resyncs: AtomicU64,
    pub tap_drops: AtomicU64,
    /// Written by the callbacks.
    pub output_latency_ms: AtomicF32,
    /// Of microphones on this machine. Phones carry their own, see `external`.
    pub mic_latency_ms: AtomicF32,
    /// Speaker-to-microphone round trip measured by calibration; NaN if unknown.
    pub calibrated_ms: AtomicF32,
    pub callback_load: AtomicF32,
}
impl Default for Shared {
    fn default() -> Self {
        Self {
            playing: AtomicBool::new(false),
            generation: AtomicU32::new(0),
            gain: [AtomicF32::new(0.9), AtomicF32::new(0.0), AtomicF32::new(0.5)],
            fill_level: AtomicF32::new(0.9),
            fill: AtomicF32::new(0.0),
            mic_gain: AtomicF32::new(1.0),
            master: AtomicF32::new(0.9),
            key: AtomicF32::new(0.0),
            monitor: AtomicU8::new(MONITOR_WET),
            guard: AtomicU8::new(GUARD_AUTO),
            headphones: AtomicBool::new(false),
            clock: PositionClock::default(),
            head: SeqCell::default(),
            ended: AtomicU32::new(0),
            ended_at_ns: AtomicU64::new(0),
            underruns: AtomicU64::new(0),
            mic_resyncs: AtomicU64::new(0),
            tap_drops: AtomicU64::new(0),
            output_latency_ms: AtomicF32::new(0.0),
            mic_latency_ms: AtomicF32::new(0.0),
            calibrated_ms: AtomicF32::new(f32::NAN),
            callback_load: AtomicF32::new(0.0),
        }
    }
}
impl Shared {
    /// See `AudioSettings::feedback_guard`.
    pub fn set_guard(&self, on: Option<bool>) {
        self.guard
            .store(on.map_or(GUARD_AUTO, |on| if on { GUARD_ON } else { GUARD_OFF }), Relaxed);
    }
    /// Delay between a sample being rendered and its echo (or the singer's answer to it) arriving
    /// at the same callback: calibrated if possible, otherwise what the drivers report.
    pub fn round_trip_ms(&self) -> f32 {
        let c = self.calibrated_ms.get();
        if c.is_finite() { c } else { self.output_latency_ms.get() + self.mic_latency_ms.get() }
    }
    /// The part of the round trip before the singer. A calibration also covers what the driver does
    /// not know, such as a television's delay. With only phones the microphone's part is not known
    /// after a restart; that is a few milliseconds against up to 200 of a television.
    pub fn playback_ms(&self) -> f32 {
        let (c, mic) = (self.calibrated_ms.get(), self.mic_latency_ms.get());
        if c.is_finite() { (c - mic).max(0.0) } else { self.output_latency_ms.get() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clock_reports_what_is_heard() {
        let c = PositionClock::default();
        assert_eq!(c.at(5), None);
        let ms = 1_000_000;
        c.push(100 * ms, 1000.0, 1.0);
        c.push(110 * ms, 1010.0, 1.0);
        c.push(120 * ms, 5000.0, 0.5); // jump, heard at 120
        assert_eq!(c.at(105 * ms), Some(1005.0));
        assert_eq!(c.at(119 * ms), Some(1019.0));
        assert_eq!(c.at(130 * ms), Some(5005.0));
        assert_eq!(c.at(90 * ms), Some(1000.0));
        assert_eq!(c.at(9000 * ms), Some(5050.0));
    }
}
