//! Renders every effect preset, for listening:
//! `fx_demo <out dir> [vocal.flac title start_s seconds key]…`
//!
//! Always renders a synthetic singer who is out of tune on purpose; recordings can be added.

use kara_audio::{OfflineConfig, OfflineEngine, SAMPLE_RATE, SongPaths, StemFile};
use kara_core::{Chart, FxPreset, HarmonyKind, Mix, Note, Part, Transport, VoiceFx};
use kara_dsp::PitchDetector;
use kara_dsp::voice::{Limiter, VoiceChain, VoiceGuide};
use std::path::{Path, PathBuf};
use std::sync::Arc;

type Error = Box<dyn std::error::Error>;
const SR: f64 = SAMPLE_RATE as f64;

/// "Ode to Joy", with vibrato and 20 to 45 cents off, through three formants.
fn synthetic() -> (Vec<f32>, Chart) {
    let tune = [
        (64, 1.0),
        (64, 1.0),
        (65, 1.0),
        (67, 1.0),
        (67, 1.0),
        (65, 1.0),
        (64, 1.0),
        (62, 1.0),
        (60, 1.0),
        (60, 1.0),
        (62, 1.0),
        (64, 1.0),
        (64, 1.5),
        (62, 0.5),
        (62, 2.0),
    ];
    let beat = 0.5;
    let (mut notes, mut x, mut at, mut phase, mut midi) = (vec![], vec![], 0.0, 0.0f64, 64.0f64);
    let mut state = [[0.0f64; 2]; 3];
    for (k, (note, beats)) in tune.into_iter().enumerate() {
        let (note, len): (i32, f64) = (note, beats * beat);
        notes.push(Note {
            start_ms: (at * 1000.0) as u32,
            end_ms: ((at + len * 0.92) * 1000.0) as u32,
            midi: note as f32,
            part: Part::A,
            line: None,
            token: None,
            confidence: 1.0,
        });
        let wrong = [0.35, -0.3, 0.45, -0.4, 0.2][k % 5];
        for i in 0..(len * SR) as usize {
            let t = i as f64 / SR;
            midi += (note as f64 + wrong - midi) * 0.0008;
            let vib = 0.25 * (t * 4.0).min(1.0) * (std::f64::consts::TAU * 5.6 * t).sin();
            let hz = 440.0 * 2f64.powf((midi + vib - 69.0) / 12.0);
            phase = (phase + hz / SR).fract();
            let source = if phase < 0.6 {
                (std::f64::consts::PI * phase / 0.6).sin().powi(2) * phase
            } else {
                0.0
            } - 0.18;
            let env = (t / 0.03).min(1.0) * ((len * 0.92 - t) / 0.05).clamp(0.0, 1.0);
            let mut y = 0.0;
            for (z, (f, q, g)) in
                state.iter_mut().zip([(700.0, 9.0, 1.0), (1200.0, 11.0, 0.7), (2800.0, 16.0, 0.6)])
            {
                let w = std::f64::consts::TAU * f / SR;
                let (r, c) = (1.0 - w / (2.0 * q), 2.0 * w.cos());
                let s = source * w + r * c * z[0] - r * r * z[1];
                *z = [s, z[0]];
                y += g * s;
            }
            x.push((y * env * 0.5) as f32);
        }
        at += len;
    }
    let peak = x.iter().fold(0.0f32, |a, b| a.max(b.abs()));
    x.iter_mut().for_each(|s| *s *= 0.4 / peak);
    (
        x,
        Chart {
            version: 1,
            song_id: String::new(),
            lines: vec![],
            notes,
            offset_ms: 0,
            beats_ms: vec![],
            downbeats_ms: vec![],
        },
    )
}

fn recording(path: &str, start: f64, seconds: f64) -> Result<Vec<f32>, Error> {
    let empty = Chart {
        version: 1,
        song_id: String::new(),
        lines: vec![],
        notes: vec![],
        offset_ms: 0,
        beats_ms: vec![],
        downbeats_ms: vec![],
    };
    let mut e = OfflineEngine::new(OfflineConfig { scoring: false, ..Default::default() });
    e.load(
        &SongPaths {
            original: Some(StemFile { path: PathBuf::from(path), gain_db: 0.0 }),
            ..Default::default()
        },
        &empty,
    )?;
    let mix = Mix { instrumental: 1.0, lead: 1.0, backing: 1.0, mic: 0.0 };
    e.set_transport(&Transport {
        playing: true,
        position_ms: start * 1000.0,
        mix,
        ..Default::default()
    });
    let mut x: Vec<f32> = e
        .render((seconds * SR) as usize, |_, _| 0.0)?
        .chunks_exact(2)
        .map(|f| (f[0] + f[1]) * 0.5)
        .collect();
    let peak = x.iter().fold(1e-6f32, |a, b| a.max(b.abs()));
    x.iter_mut().for_each(|s| *s *= 0.5 / peak);
    Ok(x)
}

/// Every voiced frame as a note, only good for finding the key.
fn heard(x: &[f32]) -> Chart {
    let mut frames = vec![];
    PitchDetector::new(SAMPLE_RATE as f32).push(x, &mut frames);
    let notes = frames
        .iter()
        .filter_map(|f| {
            Some(Note {
                start_ms: f.t_ms as u32,
                end_ms: f.t_ms as u32 + 10,
                midi: f.midi?,
                part: Part::A,
                line: None,
                token: None,
                confidence: 1.0,
            })
        })
        .collect();
    Chart {
        version: 1,
        song_id: String::new(),
        lines: vec![],
        notes,
        offset_ms: 0,
        beats_ms: vec![],
        downbeats_ms: vec![],
    }
}

fn write(path: &Path, l: &[f32], r: &[f32]) -> Result<(), Error> {
    let mut both: Vec<f32> = l.iter().zip(r).flat_map(|(l, r)| [*l, *r]).collect();
    Limiter::new(SAMPLE_RATE as f32).process(&mut both);
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec)?;
    both.iter().try_for_each(|s| w.write_sample((s * 32767.0) as i16))?;
    Ok(w.finalize()?)
}

fn main() -> Result<(), Error> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = PathBuf::from(
        args.first().ok_or("usage: fx_demo <out dir> [vocal.flac title start_s seconds key]…")?,
    );
    let (x, chart) = synthetic();
    let mut voices = vec![(
        "synthetic".to_string(),
        x,
        VoiceGuide::new(Some(&chart), Some("C"), Some(120.0)),
        Some(0.0),
    )];
    for a in args[1..].chunks(5) {
        let [path, title, start, seconds, key] = a else {
            return Err("five values per recording".into());
        };
        let key = (key != "-").then_some(key.as_str());
        let x = recording(path, start.parse()?, seconds.parse()?)?;
        // No chart: tune towards the scale, estimated from what is sung if the key is not given.
        let guide = VoiceGuide::new(Some(&heard(&x)), key, None);
        voices.push((title.clone(), x, guide, None));
    }
    let off = FxPreset::Off.fx();
    let mut list: Vec<(String, VoiceFx)> =
        FxPreset::ALL.iter().map(|p| (format!("{p:?}").to_lowercase(), p.fx())).collect();
    let harmony = |harmony| VoiceFx { harmony, harmony_level: 0.7, ..FxPreset::Natural.fx() };
    list.extend([
        ("harmony-double".into(), harmony(HarmonyKind::Double)),
        ("harmony-both".into(), harmony(HarmonyKind::Both)),
        ("shift-up4".into(), VoiceFx { voice_shift: 4.0, ..off.clone() }),
        ("formant-down3".into(), VoiceFx { voice_formant: -3.0, ..off }),
    ]);
    for (name, mut x, guide, position) in voices {
        let dir = out.join(&name);
        std::fs::create_dir_all(&dir)?;
        x.resize(x.len() + SAMPLE_RATE as usize * 2, 0.0);
        write(&dir.join("00-before.wav"), &x, &x)?;
        let guide = Arc::new(guide);
        for (i, (fx_name, fx)) in list.iter().enumerate() {
            let mut c = VoiceChain::new(SAMPLE_RATE as f32);
            c.set_fx(fx);
            c.set_guide(Some(guide.clone()));
            c.set_position(position, 1.0);
            let (mut l, mut r) = (vec![0.0; x.len()], vec![0.0; x.len()]);
            c.process(&x, &mut l, &mut r);
            write(&dir.join(format!("{:02}-{fx_name}.wav", i + 1)), &l, &r)?;
        }
        println!("{}: {} files", dir.display(), list.len() + 1);
    }
    Ok(())
}
