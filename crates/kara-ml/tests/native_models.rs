//! Runs the native engine with its real models. Downloads about 2 GB on the first run.
//!
//!     KARAOKE_MODELS=… cargo test -p kara-ml --test native_models -- --ignored --nocapture
//!
//! `KARA_TEST_SONG` may name a song to separate, transcribe and align as well.
#![cfg(feature = "native")]

use kara_core::{Lang, StemKind};
use kara_ml::{
    AlignLine, AlignRequest, MelodyRequest, MlEngine, ModelStore, SeparateRequest, StaticTools,
    TaskCtx, TaskEvent, ToolProvider, TranscribeRequest,
    native::{NativeEngine, ffmpeg},
};
use std::{path::PathBuf, sync::Arc, time::Instant};

/// `KARA_SEPARATOR` names the separation model.
fn engine() -> (NativeEngine, TaskCtx) {
    let dir = std::env::var_os("KARAOKE_MODELS").map(PathBuf::from).expect("set KARAOKE_MODELS");
    let ctx = TaskCtx::new(Default::default(), |e| {
        if let TaskEvent::Preparing { step, value } = e
            && ((value * 100.0) as u32).is_multiple_of(25)
        {
            println!("{step} {:.0}%", value * 100.0)
        }
    });
    let e = NativeEngine::new(ModelStore::open(dir).unwrap(), Arc::new(StaticTools::default()));
    let mut s =
        kara_core::AppSettings::for_scenario(kara_core::Scenario::Personal, String::new()).models;
    if let Ok(m) = std::env::var("KARA_SEPARATOR") {
        s.overrides.insert("separation".into(), m);
    }
    e.configure(&s);
    (e, ctx)
}
const SR: u32 = 48_000;
/// A sung-like tone per note: harmonics with a vowel-shaped spectrum and a little vibrato.
fn melody(notes: &[(u32, u32, f32)], total_ms: u32) -> Vec<f32> {
    let mut x = vec![0.0f32; (total_ms * (SR / 1000)) as usize];
    for (a, b, midi) in notes {
        let mut phase = 0.0f32;
        let n = (a * 48) as usize..(b * 48) as usize;
        let len = n.len() as f32;
        for (k, i) in n.enumerate() {
            let t = k as f32 / SR as f32;
            let f = 440.0
                * 2f32.powf((midi - 69.0 + 0.2 * (t * 5.5 * std::f32::consts::TAU).sin()) / 12.0);
            phase += f / SR as f32;
            let env = (k as f32 / 1500.0).min((len - k as f32) / 1500.0).min(1.0);
            for h in 1..=12 {
                let fh = f * h as f32;
                let g = (-((fh - 700.0) / 400.0).powi(2)).exp()
                    + 0.5 * (-((fh - 1200.0) / 400.0).powi(2)).exp()
                    + 0.05;
                x[i] += 0.15 * g * env * (phase * h as f32 * std::f32::consts::TAU).sin();
            }
        }
    }
    x
}
async fn save(x: &[f32], p: &std::path::Path) {
    let st: Vec<f32> = x.iter().flat_map(|v| [*v, *v]).collect();
    let ff = StaticTools::default().ffmpeg(&TaskCtx::detached()).await.unwrap();
    ffmpeg::encode_flac(&ff, &st, SR, x.len() as u64, p).await.unwrap();
}

#[tokio::test]
#[ignore = "needs model files"]
async fn pitch_and_notes() {
    let (e, ctx) = engine();
    let d = tempfile::tempdir().unwrap();
    let notes = [(500, 1100, 60.0), (1200, 1800, 64.0), (1900, 2900, 67.0), (3400, 4400, 57.0)];
    let f = d.path().join("a.flac");
    save(&melody(&notes, 5000), &f).await;
    let m = e
        .melody(MelodyRequest { input: f, mix: None, bpm: None, notes_only: false }, &ctx)
        .await
        .unwrap();
    println!("{:?}", m.notes.iter().map(|n| (n.start_ms, n.end_ms, n.midi)).collect::<Vec<_>>());
    assert_eq!(m.notes.len(), notes.len());
    for (n, (a, b, midi)) in m.notes.iter().zip(notes) {
        assert!(
            (n.midi - midi).abs() < 0.4
                && n.start_ms.abs_diff(a) < 90
                && n.end_ms.abs_diff(b) < 120,
            "{n:?}"
        )
    }
    assert_eq!(m.f0.cents.len(), m.f0.rms_db.len());
    assert!((m.f0.cents.len() as f32 * m.f0.hop_ms - 5000.0).abs() < 60.0);
}

#[tokio::test]
#[ignore = "needs model files"]
async fn separation_keeps_every_sample() {
    let (e, ctx) = engine();
    let d = tempfile::tempdir().unwrap();
    // Noise bursts as drums under the tone; not a real song, but the arithmetic must hold.
    let mut x = melody(&[(500, 4000, 60.0), (4500, 9000, 64.0)], 10_003);
    let mut s = 1u32;
    for (i, v) in x.iter_mut().enumerate() {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        let t = i % 24_000;
        if t < 3000 {
            *v += ((s >> 16) as f32 / 32768.0 - 1.0) * 0.3 * (1.0 - t as f32 / 3000.0)
        }
    }
    let f = d.path().join("mix.flac");
    save(&x, &f).await;
    let t = Instant::now();
    let o = e
        .separate(
            SeparateRequest { input: f.clone(), out_dir: d.path().into(), lang: Lang::En },
            &ctx,
        )
        .await
        .unwrap();
    println!(
        "10 s separated in {:.1} s: {:?}",
        t.elapsed().as_secs_f32(),
        o.files.keys().collect::<Vec<_>>()
    );
    let ff = StaticTools::default().ffmpeg(&ctx).await.unwrap();
    let load = |p: PathBuf| {
        let (ff, ctx) = (ff.clone(), ctx.clone());
        async move { ffmpeg::decode(&ff, &p, SR, 2, &ctx).await.unwrap() }
    };
    let (mix, inst, voc) = (
        load(f).await,
        load(o.get(StemKind::Instrumental).unwrap().clone()).await,
        load(o.get(StemKind::Vocals).unwrap().clone()).await,
    );
    assert_eq!((mix.len(), mix.len()), (inst.len(), voc.len()), "stems have the length of the mix");
    let err = mix.iter().zip(&inst).zip(&voc).map(|((m, i), v)| (m - i - v).powi(2)).sum::<f32>()
        / mix.iter().map(|m| m * m).sum::<f32>();
    println!("residual {:.1} dB", 10.0 * err.log10());
    assert!(err < 1e-3);
}

#[tokio::test]
#[ignore = "needs model files and KARA_TEST_SONG"]
async fn real_song() {
    let Some(song) = std::env::var_os("KARA_TEST_SONG").map(PathBuf::from) else {
        return println!("KARA_TEST_SONG is not set");
    };
    let (e, ctx) = engine();
    let d = tempfile::tempdir().unwrap();
    let t = Instant::now();
    let o = e
        .separate(
            SeparateRequest { input: song, out_dir: d.path().into(), lang: Lang::Unknown },
            &ctx,
        )
        .await
        .unwrap();
    println!("separated in {:.1} s", t.elapsed().as_secs_f32());
    // `KARA_KEEP` takes the result to listen to, or to compare.
    if let Some(to) = std::env::var_os("KARA_KEEP").map(PathBuf::from) {
        for p in o.files.values() {
            std::fs::copy(p, to.join(p.file_name().unwrap())).unwrap();
        }
        return;
    }
    let v = o.get(StemKind::Lead).unwrap().clone();
    let t = Instant::now();
    println!("language {:?}", e.detect_language(v.clone(), &ctx).await.unwrap());
    let h = e
        .transcribe(TranscribeRequest { input: v.clone(), lang: Lang::Unknown }, &ctx)
        .await
        .unwrap();
    println!("transcribed in {:.1} s", t.elapsed().as_secs_f32());
    for s in &h.segments {
        println!("{:>6}–{:<6} {}", s.start_ms, s.end_ms, s.text)
    }
    let lines: Vec<AlignLine> = h
        .segments
        .iter()
        .take(6)
        .enumerate()
        .map(|(i, s)| AlignLine {
            id: i.to_string(),
            text: s.text.clone(),
            tokens: s.tokens.iter().map(|t| t.text.clone()).collect(),
            start_ms: None,
            end_ms: None,
            kana: None,
            voice: None,
        })
        .collect();
    // Aligning what was just read has to give the same times back.
    let a = e
        .align(
            AlignRequest { input: v, lang: h.lang, lines, voices: Default::default(), pair: None },
            &ctx,
        )
        .await
        .unwrap();
    for (l, s) in a.lines.iter().zip(&h.segments) {
        println!("{:?} vs {}", l.tokens.first(), s.start_ms)
    }
}
