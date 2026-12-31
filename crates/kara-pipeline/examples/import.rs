//! Imports one song and prints what happens.
//!
//!     cargo run -p kara-pipeline --example import -- <file|url> [options]
//!
//! Options: --tier auto|max|standard|light|off, --lyrics <file>, --lang <code>, --title <t>,
//! --artist <a>, --no-search, --no-wait (do not wait for a free GPU),
//! --simple, --text (print the first lines of the lyrics).
//! --download (install missing models and tools; otherwise make do with what is there), --redo (the
//! argument is a song id; finds and times its lyrics again), --stages align,melody (do these again
//! instead), --export <file.kara> (write the finished song to one file). A .kara file is imported
//! without any models. Folders come from KARAOKE_DATA and KARAOKE_MODELS.

use anyhow::{Context, bail};
use kara_core::*;
use kara_pipeline::{PipelineEvent, Stack};
use std::{
    path::{Path, PathBuf},
    time::Instant,
};

fn parse<T: serde::de::DeserializeOwned>(v: &str) -> anyhow::Result<T> {
    serde_json::from_value(v.into()).with_context(|| format!("unknown value {v}"))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "warn,kara_pipeline=info,kara_ml=info".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    let dir =
        |k: &str, d: &str| std::env::var_os(k).map_or_else(|| PathBuf::from(d), PathBuf::from);
    let (data, models) = (dir("KARAOKE_DATA", "data"), dir("KARAOKE_MODELS", "models"));
    let mut settings = AppSettings::for_scenario(Scenario::Personal, String::new());
    let mut req = ImportRequest {
        source: ImportSource::Url { url: String::new() },
        title: None,
        artist: None,
        lang: None,
        keep_video: None,
        lyrics: None,
        enqueue_room: None,
        playlist_id: None,
        mode: Default::default(),
        temporary: false,
        for_room: false,
        max_minutes: None,
        duration_ms: None,
        shown_title: None,
        keep: None,
        duet: None,
        again: false,
    };
    let mut source = None;
    let (mut text, mut download) = (false, false);
    let mut to: Option<PathBuf> = None;
    let mut stages = vec![Stage::Lyrics];
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = || args.next().with_context(|| format!("{a} needs a value"));
        match a.as_str() {
            "--tier" => settings.models.tier = parse(&value()?)?,
            "--lang" => req.lang = Some(parse(&value()?)?),
            "--title" => req.title = Some(value()?),
            "--artist" => req.artist = Some(value()?),
            "--lyrics" => req.lyrics = Some(std::fs::read_to_string(value()?)?),
            "--no-search" => settings.import.lyric_providers.clear(),
            "--simple" => req.mode = ImportMode::Simple,
            "--export" => to = Some(value()?.into()),
            "--redo" => req.source = ImportSource::Upload { upload_id: "redo".into() },
            "--stages" => stages = value()?.split(',').map(parse).collect::<anyhow::Result<_>>()?,
            "--text" => text = true,
            "--download" => download = true,
            "--no-wait" => settings.models.wait_for_vram = false,
            s if s.starts_with("--") => bail!("unknown option {s}"),
            s => source = Some(s.to_string()),
        }
    }
    let redo = req.source == ImportSource::Upload { upload_id: "redo".into() };
    let Some(source) = source else { bail!("usage: import <file|url> [options]") };
    let id = source.clone();
    req.source = if source.starts_with("http://") || source.starts_with("https://") {
        ImportSource::Url { url: source }
    } else {
        ImportSource::File { path: std::path::absolute(source)?.to_string_lossy().into_owned() }
    };

    let stack = Stack::open(&data, &models, &settings).await?;
    let hw = stack.engine.hardware();
    println!(
        "{} cores, {} MB RAM, {} GPU(s), tier {:?}",
        hw.cores,
        hw.ram_mb,
        hw.gpus.len(),
        stack.engine.tier()
    );
    let p = &stack.pipeline;
    if let ImportSource::File { path } = &req.source
        && path.ends_with(".kara")
    {
        let start = Instant::now();
        let r = p
            .import_archive_file(Path::new(path), &[], OnDuplicate::Skip, None, &Default::default())
            .await?;
        println!("{:.1} s", start.elapsed().as_secs_f32());
        for (i, s, o) in &r.songs {
            println!("{i}: {o:?}");
            show(p.library(), &s.id, text)?;
        }
        for f in &r.failed {
            println!("{f:?}")
        }
        stack.shutdown().await;
        return Ok(());
    }
    let mut events = p.subscribe();
    let job = if redo { p.reprocess(&id, &stages, None)? } else { p.submit(req, None)? };
    let start = Instant::now();
    let (mut last, mut asked) = (String::new(), false);
    let mut times: Vec<(Stage, f32, Option<f32>)> = vec![];
    loop {
        let e = tokio::select! {
            e = events.recv() => e,
            _ = tokio::signal::ctrl_c() => { stack.shutdown().await; println!("stopped; the import continues on the next start"); return Ok(()) }
        };
        let j = match e {
            Ok(PipelineEvent::JobUpdated(j)) if j.id == job.id => j,
            Ok(PipelineEvent::SongReady { song, .. }) => {
                println!(
                    "{:7.1}s can be sung now (stems: {})",
                    start.elapsed().as_secs_f32(),
                    song.readiness.stems
                );
                continue;
            }
            Ok(_) => continue,
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => p.get(&job.id)?,
            Err(e) => return Err(e.into()),
        };
        let t = start.elapsed().as_secs_f32();
        for s in &j.stages {
            let known = times.iter().position(|x| x.0 == s.stage);
            match (s.state, known) {
                (StageState::Running, None) => times.push((s.stage, t, None)),
                (StageState::Done | StageState::Failed, Some(i)) => {
                    times[i].2.get_or_insert(t);
                }
                _ => {}
            }
        }
        let stages: Vec<String> = j
            .stages
            .iter()
            .filter(|s| s.state == StageState::Running)
            .map(|s| format!("{:?} {:.0}%", s.stage, s.progress * 100.0))
            .collect();
        let line = format!(
            "{:?} {:3.0}% {}{}",
            j.state,
            j.progress * 100.0,
            stages.join(", "),
            j.eta_ms.map(|e| format!("  ~{:.0}s left", e / 1000.0)).unwrap_or_default()
        );
        // Seen twice if the first download fails; then this gives up.
        if let Some(q) = &j.needs_models
            && !asked
        {
            asked = true;
            println!(
                "needs:{}",
                q.items
                    .iter()
                    .map(|i| format!(" {} ({:.0} MB)", i.name, i.bytes / 1e6))
                    .collect::<String>()
            );
            let a = if download {
                ModelAnswer::Download
            } else if q.can_use_installed {
                ModelAnswer::UseInstalled
            } else {
                p.cancel(&j.id)?;
                bail!("run again with --download to install them")
            };
            p.answer_models(&j.id, a, false)?;
        }
        if line != last {
            println!("{:7.1}s {line}", start.elapsed().as_secs_f32());
            last = line;
        }
        if j.finished_at.is_none() {
            continue;
        }
        for s in &j.stages {
            println!(
                "  {:?}: {:?} {}",
                s.stage,
                s.state,
                times
                    .iter()
                    .find(|x| x.0 == s.stage)
                    .and_then(|x| Some(format!("{:.1} s, from {:.1} s", x.2? - x.1, x.1)))
                    .unwrap_or_default()
            )
        }
        if let Some(e) = &j.error {
            println!("  problem: {:?}: {}", e.code, e.message)
        }
        let id = j.song_id.context("nothing was imported")?;
        show(p.library(), &id, text)?;
        if let Some(to) = &to {
            let start = Instant::now();
            let e = p.export(
                &ExportOptions {
                    song_ids: vec![id.clone()],
                    playlist_id: None,
                    video: true,
                    original: true,
                },
                None,
                &Default::default(),
            )?;
            e.save(to, &Default::default())?;
            println!(
                "  {}: {:.1} MB in {:.1} s",
                e.file_name,
                e.len() as f64 / 1e6,
                start.elapsed().as_secs_f32()
            );
        }
        stack.shutdown().await;
        return if j.state == JobState::Done {
            Ok(())
        } else {
            bail!("import ended as {:?}", j.state)
        };
    }
}

fn show(lib: &kara_pipeline::Library, id: &str, text: bool) -> anyhow::Result<()> {
    let s = lib.require(id)?;
    println!(
        "\n{} / {}  [{:?}] {} ms\n  {}",
        s.title,
        s.artist,
        s.lang,
        s.duration_ms,
        Path::new(&lib.dir(id)?).display()
    );
    println!(
        "  ready: {:?}\n  quality: {:?}\n  bpm {:?}, key {:?}, range {:?}, difficulty {:?}, preview {} ms",
        s.readiness, s.quality, s.bpm, s.musical_key, s.range, s.difficulty, s.preview_ms
    );
    for (k, a) in &s.stems {
        println!("  {k}: {} ({:.1} MB, {:+.1} dB)", a.path, a.bytes / 1e6, a.gain_db)
    }
    for x in &s.sections {
        println!("  {:?} {}–{}", x.kind, x.start_ms, x.end_ms)
    }
    if let Ok(c) = lib.chart(id) {
        println!("  {} lines, {} notes, {} beats", c.lines.len(), c.notes.len(), c.beats_ms.len());
        // Below half, the editor asks for a look.
        let tokens = c
            .lines
            .iter()
            .flat_map(|l| &l.tokens)
            .filter(|t| t.text.chars().any(char::is_alphanumeric));
        println!(
            "  flagged lines: {}, flagged words: {} of {}, notes on words: {}, open conflicts: {}",
            c.lines.iter().filter(|l| l.confidence < 0.5).count(),
            tokens.clone().filter(|t| t.confidence < 0.3).count(),
            tokens.count(),
            c.notes.iter().filter(|n| n.token.is_some()).count(),
            lib.conflicts(id)?.iter().filter(|c| !c.resolved).count()
        );
        for c in lib.candidates(id)? {
            println!(
                "  candidate {:?}: words {}, lines {}, length {:?}, match {:?}",
                c.origin, c.has_word_sync, c.has_line_sync, c.duration_ms, c.match_score
            )
        }
        for l in c.lines.iter().take(if text { 6 } else { 0 }) {
            println!(
                "  {:>7} {}",
                l.start_ms,
                l.tokens
                    .iter()
                    .map(|t| format!("{}<{}>", t.text, t.end_ms - t.start_ms))
                    .collect::<String>()
            )
        }
    }
    let p = lib.check(&[]);
    if !p.is_empty() {
        println!("  damaged: {p:?}")
    }
    Ok(())
}
