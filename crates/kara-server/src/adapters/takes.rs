//! Playback and mixing after singing: kara-audio computes the sound, and what goes into a video is
//! then converted to AAC by ffmpeg.
use crate::services::*;
use async_trait::async_trait;
use kara_audio::{
    SongPaths,
    take::{self, Cut, Mix, Stem, Voice, VoiceGuide},
};
use kara_core::*;
use kara_media::{Tools, ToolsOptions, decode};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::SystemTime,
};
use tokio_util::sync::CancellationToken;

/// Loudness of files; recomputed when a file changes.
type Levels = HashMap<(PathBuf, u64, Option<SystemTime>, String), Option<f32>>;
pub struct Studio {
    tools: PathBuf,
    proxy: Option<String>,
    levels: Arc<Mutex<Levels>>,
}
impl Studio {
    pub fn new(tools: PathBuf, proxy: Option<String>) -> Self {
        Self { tools, proxy, levels: Default::default() }
    }
}

async fn work<T: Send + 'static>(
    f: impl FnOnce() -> kara_audio::Result<T> + Send + 'static,
) -> SvcResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))?
        .map_err(Into::into)
}
fn guide(t: &TakeSong, p: &SongPaths) -> Arc<VoiceGuide> {
    Arc::new(VoiceGuide::new(t.chart.as_ref(), p.musical_key.as_deref(), p.bpm))
}
fn cached(
    levels: &Mutex<Levels>,
    path: &Path,
    what: String,
    f: impl FnOnce() -> Option<f32>,
) -> Option<f32> {
    let m = std::fs::metadata(path).ok()?;
    let key = (path.to_path_buf(), m.len(), m.modified().ok(), what);
    if let Some(v) = levels.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return *v;
    }
    let v = f();
    let mut l = levels.lock().unwrap_or_else(|e| e.into_inner());
    if l.len() > 500 {
        l.clear();
    }
    l.insert(key, v);
    v
}

#[async_trait]
impl Takes for Studio {
    async fn voice(
        &self,
        t: TakeSong,
        raw: PathBuf,
        sung: Vec<KeyMark>,
        fx: VoiceFx,
        mono: bool,
        out: PathBuf,
        cancel: CancellationToken,
    ) -> SvcResult<()> {
        work(move || {
            let g = guide(&t, &SongPaths::from_song(&t.dir, &t.song));
            take::voice(&raw, &fx, &sung, Some(g), &t.meta, mono, &out, &mut |_| {
                !cancel.is_cancelled()
            })
        })
        .await
    }
    async fn stem(
        &self,
        t: TakeSong,
        stem: StemKind,
        out: PathBuf,
        cancel: CancellationToken,
    ) -> SvcResult<bool> {
        let which = match stem {
            StemKind::Lead | StemKind::Vocals | StemKind::Male | StemKind::Female => Stem::Lead,
            StemKind::Backing => Stem::Backing,
            StemKind::Instrumental | StemKind::Original => Stem::Instrumental,
        };
        work(move || {
            take::stem(&SongPaths::from_song(&t.dir, &t.song), which, &t.meta, &out, &mut |_| {
                !cancel.is_cancelled()
            })
        })
        .await
    }
    async fn mix(
        &self,
        t: TakeSong,
        m: MixPlan,
        out: PathBuf,
        cancel: CancellationToken,
    ) -> SvcResult<()> {
        let paths = SongPaths::from_song(&t.dir, &t.song);
        let job = Mix {
            guide: Some(guide(&t, &paths)),
            paths,
            meta: t.meta,
            instrumental: m.instrumental,
            backing: m.backing,
            lead: m.lead,
            fill: m.fill,
            duration_ms: t.song.duration_ms as f64,
            cut: m.cut.map(|c| Cut {
                start_ms: c.from,
                end_ms: c.to,
                fade_in_ms: c.fade_in,
                fade_out_ms: c.fade_out,
            }),
            voices: m
                .voices
                .into_iter()
                .map(|v| Voice {
                    path: v.raw,
                    fx: v.fx,
                    gain: v.gain,
                    delay_ms: v.delay_ms,
                    windows: v.windows,
                    keys: v.keys,
                })
                .collect(),
        };
        let (aac, stop) = (m.format == TakeFormat::M4a, cancel.clone());
        // The ending is still .part, so an interrupted file is cleaned up with the temporary files.
        let flac = if aac { out.with_extension("flac.part") } else { out.clone() };
        let to = flac.clone();
        work(move || take::mix(&job, &to, &mut |_| !stop.is_cancelled())).await?;
        if !aac {
            return Ok(());
        }
        let r = async {
            let f = Tools::new(
                self.tools.clone(),
                ToolsOptions { proxy: self.proxy.clone(), ..Default::default() },
            )?
            .ffmpeg()
            .await?;
            decode::encode_aac(&f, &flac, &out, &cancel).await
        }
        .await;
        let _ = tokio::fs::remove_file(&flac).await;
        r.map_err(Into::into)
    }
    async fn delay(
        &self,
        t: TakeSong,
        raw: PathBuf,
        cancel: CancellationToken,
    ) -> SvcResult<TakeDelay> {
        work(move || {
            let line: Option<F0Track> = std::fs::read(t.dir.join("f0.json"))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok());
            take::delay(
                &SongPaths::from_song(&t.dir, &t.song),
                &raw,
                line.as_ref(),
                &t.meta,
                &mut |_| !cancel.is_cancelled(),
            )
        })
        .await
    }
    async fn gains(
        &self,
        dir: PathBuf,
        song: Song,
        voices: Vec<(PathBuf, Vec<(f64, f64)>, f32)>,
    ) -> SvcResult<Vec<f32>> {
        let levels = self.levels.clone();
        work(move || {
            let paths = SongPaths::from_song(&dir, &song);
            let base = paths.instrumental.as_ref().or(paths.original.as_ref()).and_then(|f| {
                cached(&levels, &f.path, format!("song {}", f.gain_db), || {
                    take::song_level_db(&paths)
                })
            });
            Ok(voices
                .into_iter()
                .map(|(p, w, rate)| {
                    let meta = VoiceMeta { rate, keys: vec![], fx: None };
                    match (
                        cached(&levels, &p, format!("{rate} {w:?}"), || {
                            take::level_db(&p, &meta, &w)
                        }),
                        base,
                    ) {
                        (Some(v), Some(s)) => take::suggest_gain_db(v, s),
                        _ => 0.0,
                    }
                })
                .collect())
        })
        .await
    }
}
