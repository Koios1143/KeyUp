//! Scores of the original singers of imported songs against the charts made from them.
//! KARA_TEST_SONGS: song folders separated by `;`, each with chart.json, f0.json and lead.flac.
//! They are the user's own imports and never leave the machine. Needs ffmpeg on PATH.
mod common;
use common::*;
use kara_core::*;
use kara_dsp::*;
use std::path::{Path, PathBuf};

const LEVELS: [Difficulty; 3] = [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard];

struct Take {
    name: String,
    chart: Chart,
    f0: F0Track,
    raw: Vec<RawPitch>,
}
fn read(p: PathBuf) -> Vec<u8> {
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}
fn take(dir: &Path) -> Take {
    let out = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(dir.join("lead.flac"))
        .args(["-ac", "1", "-ar", "44100", "-f", "f32le", "-"])
        .output()
        .expect("ffmpeg");
    assert!(out.status.success() && !out.stdout.is_empty(), "{}", dir.display());
    let audio: Vec<f32> =
        out.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let name = dir.file_name().unwrap().to_string_lossy();
    Take {
        name: name.chars().take(13).collect(),
        chart: serde_json::from_slice(&read(dir.join("chart.json"))).unwrap(),
        f0: serde_json::from_slice(&read(dir.join("f0.json"))).unwrap(),
        raw: detect(44100.0, &audio),
    }
}
fn takes() -> Vec<Take> {
    let dirs = std::env::var("KARA_TEST_SONGS").expect("KARA_TEST_SONGS");
    dirs.split(';').filter(|d| !d.is_empty()).map(|d| take(Path::new(d))).collect()
}
fn frames(raw: &[RawPitch], late: f64, up: f32) -> Vec<PitchFrame> {
    raw.iter()
        .map(|r| {
            let mut f = r.to_frame(late, 1.0);
            f.midi = f.midi.map(|m| m + up);
            f
        })
        .collect()
}
/// Per-note mistakes on top of the singing: pitch in cents, timing in ms, share of wrong and
/// missing notes.
fn mistakes(
    t: &Take,
    pitch: f32,
    timing: f32,
    wrong: f32,
    missing: f32,
    seed: u64,
) -> Vec<PitchFrame> {
    let mut r = Rng::new(seed);
    let mut out: Vec<PitchFrame> = t
        .raw
        .iter()
        .map(|f| PitchFrame { midi: None, confidence: 0.0, ..f.to_frame(0.0, 1.0) })
        .collect();
    let notes = &t.chart.notes;
    for (i, n) in notes.iter().enumerate() {
        let (mut off, late) =
            (pitch / 100.0 * r.normal(), (timing * r.normal() / 10.0).round() as i64);
        if r.uniform() < wrong {
            off += if r.uniform() < 0.5 { -2.0 } else { 2.0 };
        }
        if r.uniform() < missing {
            continue;
        }
        let from = if i == 0 { 0 } else { (notes[i - 1].end_ms + n.start_ms) / 20 };
        let to = notes.get(i + 1).map_or(n.end_ms / 10 + 30, |m| (n.end_ms + m.start_ms) / 20);
        for s in from..to {
            let at = usize::try_from(s as i64 + late).unwrap_or(usize::MAX);
            if let Some(f) = t.raw.get(s as usize)
                && at < out.len()
            {
                out[at] = PitchFrame {
                    t_ms: out[at].t_ms,
                    midi: f.midi.map(|m| m + off),
                    confidence: f.confidence,
                    rms_db: f.rms_db,
                };
            }
        }
    }
    out
}

#[test]
#[ignore = "needs imported songs, see the top of the file"]
fn original_singers() {
    let all = takes();
    for (i, t) in all.iter().enumerate() {
        println!("\n== {} ({} notes)", t.name, t.chart.notes.len());
        let show = |name: &str, f: &[&[PitchFrame]]| {
            let mean = |d| {
                f.iter().map(|f| score(&t.chart, Some(&t.f0), 0, d, f).total).sum::<f32>()
                    / f.len() as f32
            };
            let r = score(&t.chart, Some(&t.f0), 0, Difficulty::Normal, f[0]);
            let b = &r.breakdown;
            let v = LEVELS.map(mean);
            println!(
                "{name:<30} easy {:5.1} normal {:5.1} hard {:5.1} | pitch {:3.0} stab {:3.0} expr {:3.0} rhy {:3.0} long {:3.0} tech {:3.0} bonus {:3.1}",
                v[0],
                v[1],
                v[2],
                b.pitch,
                b.stability,
                b.expression,
                b.rhythm,
                b.long_tone,
                b.technique,
                r.bonus
            );
            v
        };
        let best = show("original singer", &[&frames(&t.raw, 0.0, 0.0)]);
        // The stored pitch line as the singer: what is lost here is the scorer's fault, the rest is
        // what the live detector does not hear in a separated voice.
        let hop = t.f0.hop_ms as f64;
        let line: Vec<PitchFrame> =
            t.f0.cents
                .iter()
                .zip(&t.f0.rms_db)
                .enumerate()
                .map(|(i, (c, db))| PitchFrame {
                    t_ms: i as f64 * hop,
                    midi: (*c > 0).then_some(*c as f32 / 100.0),
                    confidence: 0.9,
                    rms_db: *db as f32,
                })
                .collect();
        let exact = show("the stored pitch line", &[&line]);
        let (mut count, mut silent, mut off, mut octave) = (0, 0, 0, 0);
        for r in &t.raw {
            let Some(l) = line.get((r.t_ms / hop) as usize).and_then(|f| f.midi) else { continue };
            count += 1;
            match r.to_frame(0.0, 1.0).midi {
                None => silent += 1,
                Some(m) if (m - l).abs() > 1.0 => {
                    off += 1;
                    octave += i32::from((m - l - 12.0).abs() < 1.0);
                }
                _ => {}
            }
        }
        println!(
            "   live detector on the lead: nothing in {:.1} % of the line, over a semitone off in {:.1} %, of that an octave up {:.1} %",
            100.0 * silent as f32 / count as f32,
            100.0 * off as f32 / count as f32,
            100.0 * octave as f32 / count as f32
        );
        for up in [-0.5f32, 0.5, -1.0, 1.0, -3.0, 3.0] {
            show(&format!("{up:+} semitones"), &[&frames(&t.raw, 0.0, up)]);
        }
        show("150 ms late", &[&frames(&t.raw, 150.0, 0.0)]);
        for (name, p, m, w, x) in [
            ("strong", 15.0, 15.0, 0.0, 0.0),
            ("good", 30.0, 25.0, 0.02, 0.01),
            ("average", 50.0, 40.0, 0.05, 0.03),
            ("beginner", 90.0, 70.0, 0.12, 0.08),
            ("cannot hold the tune", 200.0, 120.0, 0.2, 0.15),
        ] {
            let f: Vec<_> = (0..3).map(|s| mistakes(t, p, m, w, x, s)).collect();
            show(name, &f.iter().map(|f| &f[..]).collect::<Vec<_>>());
        }
        // Somebody who follows the bars on the screen, not the record.
        show("sings the chart", &[&sing(&t.chart, &t.f0, &PERFECT, 1)]);
        let mut x = vec![0.0; t.raw.len() * 441];
        add_noise(&mut x, 0.05, 7);
        let noise = show("noise", &[&frames(&detect(44100.0, &x), 0.0, 0.0)]);
        let mut v: Vec<f32> = t.raw.iter().filter_map(|f| f.midi).collect();
        v.sort_by(f32::total_cmp);
        let m = v[v.len() / 2];
        show(
            "words on one note",
            &[&frames(&t.raw, 0.0, 0.0)
                .into_iter()
                .map(|f| PitchFrame { midi: f.midi.map(|_| m), ..f })
                .collect::<Vec<_>>()],
        );
        let other = &all[(i + 1) % all.len()];
        if all.len() > 1 {
            show(
                "a different song",
                &[&frames(&other.raw, 0.0, 0.0).into_iter().take(t.raw.len()).collect::<Vec<_>>()],
            );
        }
        assert!(noise[0] < 10.0 && best[1] > 75.0 && exact[1] > 90.0);
    }
}
