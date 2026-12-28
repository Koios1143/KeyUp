//! Plays a folder with `instrumental/lead/backing/original.(flac|wav|m4a|ogg|mp3)` and prints the
//! pitch heard by the microphone.
//!
//! play <folder> [--key N] [--rate X] [--from SECONDS] [--seconds N] [--lead LEVEL] [--master
//! LEVEL]
//!               [--out DEVICE] [--mic DEVICE | --default-mic] [--exclusive]

use anyhow::{Context, bail};
use kara_audio::{AudioEvent, Engine, SongPaths, StageAudio};
use kara_core::{AppSettings, Chart, MicConfig, Scenario, Transport};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn main() -> anyhow::Result<()> {
    let mut audio = AppSettings::for_scenario(Scenario::Personal, String::new()).audio;
    let mut t = Transport { playing: true, ..Default::default() };
    let (mut dir, mut mic, mut limit) = (None, None, f64::MAX);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = || args.next().with_context(|| format!("{a} needs a value"));
        match a.as_str() {
            "--key" => t.key = value()?.parse()?,
            "--rate" => t.rate = value()?.parse()?,
            "--from" => t.position_ms = value()?.parse::<f64>()? * 1000.0,
            "--seconds" => limit = value()?.parse()?,
            "--lead" => t.mix.lead = value()?.parse()?,
            "--master" => audio.master = value()?.parse()?,
            "--out" => audio.output_device = Some(value()?),
            "--mic" => mic = Some(value()?),
            "--default-mic" => mic = Some(String::new()),
            "--exclusive" => audio.exclusive = true,
            _ if a.starts_with("--") => bail!("unknown option {a}"),
            _ => dir = Some(PathBuf::from(a)),
        }
    }
    let dir = dir.context("usage: play <folder> [--key N] [--rate X] [--default-mic] …")?;
    audio.mics = mic
        .into_iter()
        .map(|device_id| MicConfig {
            id: "mic".into(),
            device_id,
            channel: 0,
            label: String::new(),
            gain_db: 0.0,
            fx: kara_core::VoiceFx::default(),
            enabled: true,
            profile_id: None,
        })
        .collect();

    let engine = Engine::new(&audio)?;
    let events = engine.events();
    // Without notes there is nothing to score, only pitch.
    engine.set_scoring(false);
    engine.load(
        SongPaths::from_dir(&dir),
        &Chart {
            version: 1,
            song_id: String::new(),
            lines: vec![],
            notes: vec![],
            offset_ms: 0,
            beats_ms: vec![],
            downbeats_ms: vec![],
        },
    )?;
    t.at =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs_f64() * 1000.0;
    engine.set_transport(&t);

    let start = Instant::now();
    while start.elapsed().as_secs_f64() < limit {
        match events.recv_timeout(Duration::from_millis(100)) {
            Ok(AudioEvent::Pitch { frames, .. }) => {
                if let Some((f, m)) = frames.iter().rev().find_map(|f| Some((f, f.midi?))) {
                    println!("{:8.2} s  {m:6.2}  {:5.1} dB", f.t_ms / 1000.0, f.rms_db);
                }
            }
            Ok(AudioEvent::Ended { .. }) => break,
            Ok(AudioEvent::Position { .. }) | Err(_) => {}
            Ok(e) => println!("{e:?}"),
        }
    }
    println!("at {:.0} ms\n{:#?}", engine.position_ms(), engine.status());
    Ok(())
}
