//! Recorded singing with human annotations (Vocadito) and real backing tracks. See ASSETS.md.
//! The recordings are not in the repository; tests that need them are `#[ignore]`d.
#![allow(dead_code)]

use kara_core::*;
use kara_dsp::*;
use std::path::PathBuf;

/// Everything here runs at the rate of the recordings.
pub const SR: f32 = 44100.0;

pub fn assets() -> PathBuf {
    std::env::var_os("KARA_TEST_ASSETS").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../KaraokeDev-env/assets"),
        PathBuf::from,
    )
}

/// 16-bit PCM at 44.1 kHz, split into channels.
pub fn wav(path: &std::path::Path) -> Vec<Vec<f32>> {
    let b = std::fs::read(path)
        .unwrap_or_else(|e| panic!("{}: {e}. See tests/ASSETS.md", path.display()));
    let u16_at = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
    let (mut at, mut channels) = (12, 1);
    while at + 8 <= b.len() {
        let (id, len) = (&b[at..at + 4], u32_at(at + 4));
        if id == b"fmt " {
            channels = u16_at(at + 10) as usize;
            assert_eq!((u32_at(at + 12), u16_at(at + 22)), (SR as usize, 16), "{}", path.display());
        } else if id == b"data" {
            let data = &b[at + 8..(at + 8 + len).min(b.len())];
            let x: Vec<f32> = data
                .chunks_exact(2)
                .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
                .collect();
            return (0..channels)
                .map(|c| x.iter().skip(c).step_by(channels).copied().collect())
                .collect();
        }
        at += 8 + len + (len & 1);
    }
    panic!("no audio in {}", path.display());
}

fn csv(path: PathBuf) -> Vec<Vec<f64>> {
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines()
        .map(|l| l.split(',').filter_map(|v| v.trim().parse().ok()).collect::<Vec<f64>>())
        .filter(|v| v.len() >= 2)
        .collect()
}

#[derive(Clone)]
pub struct Clip {
    pub id: usize,
    pub singer: usize,
    /// Mean pitch of the clip according to the dataset.
    pub average: f32,
    pub audio: Vec<f32>,
    /// Annotated pitch; `None` where nobody sings. One value every `hop` seconds.
    pub f0: Vec<Option<f32>>,
    pub hop: f64,
    /// (start ms, end ms, midi)
    pub notes: Vec<(f64, f64, f32)>,
}
impl Clip {
    pub fn truth(&self, t_ms: f64) -> Option<f32> {
        self.f0.get((t_ms / 1000.0 / self.hop).round().max(0.0) as usize).copied().flatten()
    }
    pub fn ms(&self) -> f64 {
        self.audio.len() as f64 / SR as f64 * 1000.0
    }
}

/// Constants may only be tuned on singers with odd numbers; results are reported on the others.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Split {
    Tune,
    Report,
}

pub fn clips(split: Split) -> Vec<Clip> {
    let root = assets().join("vocadito");
    let meta =
        std::fs::read_to_string(root.join("vocadito_metadata.csv")).expect("see tests/ASSETS.md");
    meta.lines()
        .skip(1)
        .filter_map(|l| {
            let v: Vec<&str> = l.split(',').collect();
            let (id, singer, average) =
                (v[0].parse::<usize>().ok()?, v[1][1..].parse::<usize>().ok()?, v[2].parse().ok()?);
            ((singer % 2 == 1) == (split == Split::Tune)).then(|| clip(id, singer, average))
        })
        .collect()
}
fn clip(id: usize, singer: usize, average: f32) -> Clip {
    let root = assets().join("vocadito");
    let f0 = csv(root.join(format!("Annotations/F0/vocadito_{id}_f0.csv")));
    let notes = csv(root.join(format!("Annotations/Notes/vocadito_{id}_notesA1.csv")));
    Clip {
        id,
        singer,
        average,
        audio: wav(&root.join(format!("Audio/vocadito_{id}.wav"))).swap_remove(0),
        hop: f0[1][0] - f0[0][0],
        f0: f0.iter().map(|v| (v[1] > 0.0).then(|| hz_to_midi(v[1] as f32))).collect(),
        notes: notes
            .iter()
            .map(|v| (v[0] * 1000.0, (v[0] + v[2]) * 1000.0, hz_to_midi(v[1] as f32)))
            .collect(),
    }
}

/// Stereo instrumental stems of two CC BY songs.
pub fn backings() -> Vec<(&'static str, Vec<f32>, Vec<f32>)> {
    ["en_feel", "en_badside"]
        .map(|n| {
            let mut c = wav(&assets().join(format!("backing/{n}.wav")));
            let r = c.swap_remove(1);
            (n, c.swap_remove(0), r)
        })
        .into()
}

/// Second-order section, for microphone responses.
pub fn biquad(x: &mut [f32], b: [f32; 3], a: [f32; 2]) {
    let (mut z1, mut z2) = (0.0f32, 0.0f32);
    for v in x {
        let y = b[0] * *v + z1;
        z1 = b[1] * *v - a[0] * y + z2;
        z2 = b[2] * *v - a[1] * y;
        *v = y;
    }
}
pub fn high_pass(x: &mut [f32], hz: f32) {
    let w = 2.0 * std::f32::consts::PI * hz / SR;
    let (c, al) = (w.cos(), w.sin() / std::f32::consts::SQRT_2);
    let k = 1.0 / (1.0 + al);
    biquad(
        x,
        [(1.0 + c) / 2.0 * k, -(1.0 + c) * k, (1.0 + c) / 2.0 * k],
        [-2.0 * c * k, (1.0 - al) * k],
    );
}
pub fn low_pass(x: &mut [f32], hz: f32) {
    let w = 2.0 * std::f32::consts::PI * hz / SR;
    let (c, al) = (w.cos(), w.sin() / std::f32::consts::SQRT_2);
    let k = 1.0 / (1.0 + al);
    biquad(
        x,
        [(1.0 - c) / 2.0 * k, (1.0 - c) * k, (1.0 - c) / 2.0 * k],
        [-2.0 * c * k, (1.0 - al) * k],
    );
}
pub fn peak(x: &mut [f32], hz: f32, q: f32, db: f32) {
    let w = 2.0 * std::f32::consts::PI * hz / SR;
    let (c, al, g) = (w.cos(), w.sin() / (2.0 * q), 10f32.powf(db / 40.0));
    let k = 1.0 / (1.0 + al / g);
    biquad(
        x,
        [(1.0 + al * g) * k, -2.0 * c * k, (1.0 - al * g) * k],
        [-2.0 * c * k, (1.0 - al / g) * k],
    );
}

/// Level of the sung parts, in dBFS.
pub fn sung_db(c: &Clip, x: &[f32]) -> f32 {
    let (mut e, mut n) = (0.0f64, 0usize);
    for (i, v) in x.iter().enumerate() {
        if c.truth(i as f64 / SR as f64 * 1000.0).is_some() {
            e += (*v as f64).powi(2);
            n += 1;
        }
    }
    (10.0 * (e / n.max(1) as f64 + 1e-12).log10()) as f32
}
pub fn gain(x: &mut [f32], db: f32) {
    let g = 10f32.powf(db / 20.0);
    x.iter_mut().for_each(|v| *v *= g);
}

/// Chart of a clip: one line per breath group, `up` semitones above what was sung and written
/// for a song `rate` times as fast as the recording.
pub fn chart(c: &Clip, up: f32, rate: f64) -> Chart {
    let mut lines: Vec<Line> = vec![];
    let mut notes = vec![];
    let mut last = f64::NEG_INFINITY;
    for &(a, b, m) in &c.notes {
        let (a, b) = (a * rate, b * rate);
        if a - last > 350.0 * rate || lines.last().is_some_and(|l| a - l.start_ms as f64 > 6000.0) {
            lines.push(Line {
                id: format!("L{}", lines.len()),
                start_ms: a as u32,
                end_ms: b as u32,
                part: Part::A,
                background: false,
                spoken: None,
                tokens: vec![],
                translations: Default::default(),
                origin: LyricOrigin::User,
                confidence: 1.0,
            });
        }
        let i = lines.len() - 1;
        lines[i].end_ms = b as u32;
        notes.push(Note {
            start_ms: a as u32,
            end_ms: b as u32,
            midi: m + up,
            part: Part::A,
            line: Some(i as u32),
            token: None,
            confidence: 0.9,
        });
        last = b;
    }
    Chart {
        version: 1,
        song_id: format!("vocadito-{}", c.id),
        lines,
        notes,
        offset_ms: 0,
        beats_ms: vec![],
        downbeats_ms: vec![],
    }
}

/// The reference track the importer would produce from the clean recording.
pub fn reference(c: &Clip, rate: f64) -> F0Track {
    let n = (c.ms() * rate / 10.0) as usize;
    let level = |i: usize| {
        let at = (i as f64 * 0.01 / rate * SR as f64) as usize;
        let x = &c.audio[at.saturating_sub(882).min(c.audio.len())..(at + 882).min(c.audio.len())];
        (10.0 * (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32 + 1e-12).log10())
            .clamp(-120.0, 0.0) as i8
    };
    F0Track {
        hop_ms: 10.0,
        cents: (0..n)
            .map(|i| c.truth(i as f64 * 10.0 / rate).map_or(0, |m| (m * 100.0) as u16))
            .collect(),
        rms_db: (0..n).map(level).collect(),
    }
}

/// Backing (and guide vocal) as sent to the speakers, and what the microphone picks up of it at
/// unit gain. The singer starts after `LEAD` seconds of music.
pub const LEAD: f32 = 6.0;
pub struct Playback {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub leak: Vec<f32>,
}
/// `guide` is mixed in at the level of the music when given. `drive` > 0 distorts the speaker.
pub fn playback(
    backing: &(&str, Vec<f32>, Vec<f32>),
    guide: Option<&Clip>,
    seconds: f32,
    drive: f32,
    seed: u64,
) -> Playback {
    let n = ((seconds + LEAD) * SR) as usize;
    let take = |x: &[f32]| -> Vec<f32> { x.iter().cycle().take(n).copied().collect() };
    let (mut left, mut right) = (take(&backing.1), take(&backing.2));
    if let Some(c) = guide {
        let level = 20.0 * super::common::rms(&left).max(1e-6).log10() - sung_db(c, &c.audio);
        let (g, at) = (10f32.powf(level / 20.0), (LEAD * SR) as usize);
        for (i, v) in c.audio.iter().enumerate().take(n - at) {
            left[at + i] += g * v;
            right[at + i] += g * v;
        }
    }
    let speaker = |x: &[f32]| -> Vec<f32> {
        x.iter().map(|v| if drive > 0.0 { (v * drive).tanh() / drive } else { *v }).collect()
    };
    let a = super::common::convolve(&speaker(&left), &super::common::room(SR, 14.0, 0.25, seed));
    let b =
        super::common::convolve(&speaker(&right), &super::common::room(SR, 16.5, 0.25, seed + 50));
    Playback { leak: a.iter().zip(&b).map(|(a, b)| a + b).collect(), left, right }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cleaning {
    Off,
    Cancel,
    CancelAndGuard,
}
/// Microphone audio (starting `LEAD` seconds early) through the live chain, as kara-audio runs it
/// apart from its extra "far louder than the leak" shortcut. Times count from the end of the lead.
pub fn live(mic: &[f32], p: &Playback, guide: Option<&Clip>, how: Cleaning) -> Vec<RawPitch> {
    let (mut det, mut can, mut guard) =
        (PitchDetector::listening(SR), BleedCanceller::new(SR, 350.0), BleedGuard::new());
    let mut gdet = PitchDetector::new(SR);
    guard.set_latency_ms(can.latency_ms());
    let mut voice = vec![0.0; mic.len()];
    if let Some(c) = guide {
        let at = (LEAD * SR) as usize;
        voice[at..].iter_mut().zip(&c.audio).for_each(|(v, a)| *v = *a);
    }
    let delay = if how == Cleaning::Off { 0.0 } else { can.latency_ms() } + LEAD as f64 * 1000.0;
    let (mut out, mut raw) = (vec![], vec![]);
    for i in (0..mic.len()).step_by(128) {
        let r = i..(i + 128).min(mic.len());
        let mut buf = mic[r.clone()].to_vec();
        raw.clear();
        gdet.push(&voice[r.clone()], &mut raw);
        raw.iter().for_each(|g| guard.push_guide(g));
        if how != Cleaning::Off {
            can.process_stereo(&mut buf, &p.left[r.clone()], &p.right[r]);
        }
        raw.clear();
        det.push(&buf, &mut raw);
        for f in &raw {
            let f =
                if how == Cleaning::CancelAndGuard { guard.apply(*f, &can.state()) } else { *f };
            out.push(RawPitch { t_ms: f.t_ms - delay, ..f });
        }
    }
    out
}
/// Runs jobs on four threads, keeping their order.
pub fn parallel<T: Sync, R: Send>(jobs: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::Mutex::new(vec![]);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                while let Some((i, j)) = {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    jobs.get(i).map(|j| (i, j))
                } {
                    let r = f(j);
                    done.lock().unwrap().push((i, r));
                }
            });
        }
    });
    let mut v = done.into_inner().unwrap();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}
