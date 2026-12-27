//! 唱完之後：回放、分軌與匯出用的混音。
//! 算好的檔案放在 `takes` 資料夾，檔名以 `key` 開頭，錄音刪除時一起刪；只是暫存，隨時可以重算。
use super::{
    Body,
    performances::{listenable, recording_file},
};
use crate::{
    error::{ApiResult, AppError},
    files, library, performances, profiles,
    security::Auth,
    services::{MixCut, MixPlan, TakeSong, VoicePart},
    state::{App, AppState},
    util::sha256_hex,
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, Method},
    response::Response,
};
use kara_core::*;
use std::{path::PathBuf, time::Duration};
use tokio_util::sync::CancellationToken;

/// 沒有人再用的暫存留多久，以及最多佔多少空間。
const KEEP: Duration = Duration::from_secs(6 * 3600);
const MAX_BYTES: u64 = 4 << 30;

/// 同一次演唱的檔名開頭。
pub fn key(p: &Performance) -> String {
    p.take.clone().filter(|t| crate::util::is_id(t)).unwrap_or_else(|| p.id.clone())
}
fn dir(app: &App) -> PathBuf {
    app.cfg.data_dir.join("takes")
}
/// 有人刪除錄音：混音裡也有他的聲音，全部丟掉。
pub async fn forget(app: &App, key: &str) {
    let (d, start) = (dir(app), format!("{key}~"));
    let _ = tokio::task::spawn_blocking(move || {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().starts_with(&start) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    })
    .await;
}
/// 清掉太久沒用的，總量仍然太大時從最舊的開始刪。
pub fn prune(app: &App) {
    let mut v: Vec<_> = std::fs::read_dir(dir(app))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((m.modified().ok()?, m.len(), e.path()))
        })
        .collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    let mut n = 0;
    for (at, len, path) in v {
        n += len;
        if n > MAX_BYTES || at.elapsed().is_ok_and(|a| a > KEEP) {
            let _ = std::fs::remove_file(path);
        }
    }
}
/// 來源檔案的大小與修改時間：換過檔案就要重算。不存在的檔案也算一種狀態。
async fn stamp(files: &[PathBuf]) -> String {
    let mut out = String::new();
    for f in files {
        let m = tokio::fs::metadata(f).await.ok();
        let at = m
            .as_ref()
            .and_then(|m| m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos());
        out += &format!(" {:?}", m.map(|m| (m.len(), at)));
    }
    out
}
/// 這首歌用來混音的檔案。
fn sources(t: &TakeSong) -> Vec<PathBuf> {
    t.song
        .stems
        .values()
        .map(|s| s.path.as_str())
        .chain(["chart.json"])
        .map(|f| t.dir.join(f))
        .collect()
}
/// 算過的直接用，否則算好再改名，沒算完的檔案不會被讀到。用戶端中途離開時停止。`files` 是用到的檔案。
async fn cached<F: Future<Output = ApiResult<bool>>>(
    app: &AppState,
    key: &str,
    what: &str,
    files: &[PathBuf],
    ext: &str,
    make: impl FnOnce(PathBuf, CancellationToken) -> F,
) -> ApiResult<Option<String>> {
    let from = stamp(files).await;
    let name = format!("{key}~{}.{ext}", &sha256_hex(format!("{what}{from}").as_bytes())[..24]);
    let path = dir(app).join(&name);
    let _one = app.rendering.acquire().await.map_err(AppError::internal)?;
    if let Ok(f) = std::fs::File::options().append(true).open(&path) {
        let _ = f.set_modified(std::time::SystemTime::now());
        return Ok(Some(name));
    }
    super::uploads::Space::new(app).check(0)?;
    tokio::fs::create_dir_all(dir(app)).await?;
    let a = app.clone();
    tokio::task::spawn_blocking(move || prune(&a)).await.map_err(AppError::internal)?;
    let tmp = dir(app)
        .join(format!("{key}~{}.part", crate::util::hex(&crate::util::random_bytes::<6>())));
    let cancel = CancellationToken::new();
    let _stop = cancel.clone().drop_guard();
    let r = make(tmp.clone(), cancel).await;
    if !matches!(r, Ok(true)) {
        let _ = tokio::fs::remove_file(&tmp).await;
    }
    if !r? {
        return Ok(None);
    }
    // 算的時候可能有人刪掉或換掉錄音。改名後再看一次，才不會漏掉剛好在這中間刪除的。
    let gone = || AppError::conflict("the recording has changed");
    if stamp(files).await != from {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(gone());
    }
    tokio::fs::rename(&tmp, &path).await?;
    if stamp(files).await != from {
        let _ = tokio::fs::remove_file(&path).await;
        return Err(gone());
    }
    Ok(Some(name))
}

/// 這次演唱的歌曲與譜面。
struct Sung {
    song: Song,
    chart: Option<Chart>,
}
async fn sung(app: &AppState, p: &Performance) -> ApiResult<Option<Sung>> {
    // 正在聽或匯出的歌，不要被自動清理移除。
    app.remote.library.touch(&p.song_id);
    let (id, plan, lib) = (p.song_id.clone(), p.relay.clone(), app.library());
    app.db
        .read(move |c| {
            let Some(song) = library::get(c, &id)?.filter(|s| !s.away) else { return Ok(None) };
            let mut chart: Option<Chart> =
                library::read_json(&library::dir(&lib, &id)?.join("chart.json"))?;
            if let (Some(c), Some(p)) = (&mut chart, &plan) {
                relay_chart(c, p);
            }
            Ok(Some(Sung { song, chart }))
        })
        .await
}
fn song_of(app: &App, s: Sung, meta: VoiceMeta) -> ApiResult<TakeSong> {
    Ok(TakeSong {
        dir: library::dir(&app.library(), &s.song.id)?,
        song: s.song,
        chart: s.chart,
        meta,
    })
}
fn need_voice(p: &Performance) -> ApiResult<VoiceMeta> {
    p.voice.clone().ok_or_else(|| AppError::not_found("voice"))
}
/// 同一次演唱的所有成績。
async fn all(app: &AppState, p: &Performance) -> ApiResult<Vec<Performance>> {
    let Some(t) = p.take.clone() else {
        return Ok(vec![Performance {
            score: p.score.clone().map(|s| ScoreResult { trace: vec![], ..s }),
            ..p.clone()
        }]);
    };
    app.db.read(move |c| performances::of_take(c, &t)).await
}
/// 歌曲裡的幾段時間（毫秒）。
type Spans = Vec<(f64, f64)>;
/// 每個人出聲的時間，以及輪到的人沒有錄音的時間。
fn timing(
    s: Option<&Sung>,
    list: &[Performance],
) -> (impl Fn(&Performance) -> Spans + use<>, Spans) {
    let relay = list.iter().any(|p| p.relay.is_some());
    let chart = s
        .and_then(|s| s.chart.clone())
        .filter(|_| relay || s.is_some_and(|s| s.song.parts > 1) && list.len() > 1);
    let here: Vec<Part> = list.iter().filter(|p| p.voice.is_some()).map(|p| p.part).collect();
    let fill = chart.as_ref().map(|c| unsung(c, &here)).unwrap_or_default();
    (
        move |p: &Performance| {
            chart.as_ref().filter(|_| relay).map(|c| windows(c, p.part)).unwrap_or_default()
        },
        fill,
    )
}

pub async fn take(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<Take>> {
    let p = listenable(&app, &auth, id).await?;
    let list = all(&app, &p).await?;
    let s = sung(&app, &p).await?;
    let (windows, fill) = timing(s.as_ref(), &list);
    let mut voices: Vec<TakeVoice> = list
        .iter()
        .filter_map(|p| {
            Some(TakeVoice {
                performance_id: p.id.clone(),
                meta: p.voice.clone()?,
                windows: windows(p),
                gain_db: 0.0,
            })
        })
        .collect();
    if let Some(s) = &s {
        let mut raw = vec![];
        for v in &voices {
            raw.push((
                recording_file(&app, &v.performance_id).await?,
                v.windows.clone(),
                v.meta.rate,
            ));
        }
        // 算不出來時用原本的音量，還是能聽、能調整。
        match app
            .services
            .takes
            .gains(library::dir(&app.library(), &s.song.id)?, s.song.clone(), raw)
            .await
        {
            Ok(g) => {
                for (v, g) in voices.iter_mut().zip(g) {
                    v.gain_db = g;
                }
            }
            Err(e) => tracing::warn!("loudness of {}: {}", p.id, e.message),
        }
    }
    let ids: Vec<Id> = list.iter().filter_map(|p| p.profile_id.clone()).collect();
    let people = app
        .db
        .read(move |c| ids.iter().filter_map(|i| profiles::get(c, i).transpose()).collect())
        .await?;
    Ok(Json(Take {
        id: key(&p),
        song: s.map(|s| s.song),
        performances: list,
        profiles: people,
        voices,
        fill,
    }))
}
#[derive(serde::Deserialize)]
pub struct VoiceQuery {
    #[serde(default)]
    fx: Option<String>,
    #[serde(default)]
    mono: u8,
    /** 要放進誰的伴奏：同一次演唱裡的另一份成績。每個人的 Key 不同時，移到那一份的 Key */
    #[serde(default)]
    with: Option<Id>,
}
/// 一個人的歌聲，已加上效果。
pub async fn voice(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Query(q): Query<VoiceQuery>,
    method: Method,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let p = listenable(&app, &auth, id).await?;
    let meta = need_voice(&p)?;
    let fx = match &q.fx {
        Some(f) => serde_json::from_str::<VoiceFx>(f)
            .map_err(|_| AppError::invalid("bad effect"))?
            .clamped(),
        None => meta.fx.clone().unwrap_or_default(),
    };
    let raw = recording_file(&app, &p.id).await?;
    let s = sung(&app, &p).await?.ok_or_else(|| AppError::not_found("song"))?;
    let keys = meta.keys.clone();
    let mut meta = meta;
    if let Some(w) = q.with.filter(|w| *w != p.id) {
        meta.keys = need_voice(
            all(&app, &p)
                .await?
                .iter()
                .find(|x| x.id == w)
                .ok_or_else(|| AppError::invalid("not the same take"))?,
        )?
        .keys;
    }
    let what = format!(
        "voice {keys:?} {} {} {} {} {}",
        raw.display(),
        serde_json::to_string(&fx)?,
        q.mono,
        serde_json::to_string(&meta)?,
        p.relay.as_deref().unwrap_or("")
    );
    let (t, svc) = (song_of(&app, s, meta)?, app.services.takes.clone());
    let files = [raw.clone(), t.dir.join("chart.json")];
    let name = cached(&app, &key(&p), &what, &files, "flac", |out, stop| async move {
        svc.voice(t, raw, keys, fx, q.mono != 0, out, stop).await?;
        Ok(true)
    })
    .await?;
    send(&app, name.ok_or_else(|| AppError::not_found("voice"))?, &method, &headers).await
}
/// 演唱當時的 Key 與速度的伴奏、和聲或原唱。
pub async fn stem(
    State(app): State<AppState>,
    auth: Auth,
    Path((id, stem)): Path<(String, String)>,
    method: Method,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let p = listenable(&app, &auth, id).await?;
    let stem = match stem.as_str() {
        "instrumental" => StemKind::Instrumental,
        "backing" => StemKind::Backing,
        "lead" => StemKind::Lead,
        _ => return Err(AppError::not_found("stem")),
    };
    let s = sung(&app, &p).await?.ok_or_else(|| AppError::not_found("song"))?;
    let (t, svc) = (song_of(&app, s, need_voice(&p)?)?, app.services.takes.clone());
    let what = format!(
        "stem {stem:?} {} {} {}",
        t.song.id,
        serde_json::to_string(&t.song.stems)?,
        serde_json::to_string(&(t.meta.rate, &t.meta.keys))?
    );
    let files = sources(&t);
    let name = cached(&app, &key(&p), &what, &files, "flac", |out, stop| async move {
        Ok(svc.stem(t, stem, out, stop).await?)
    })
    .await?;
    send(&app, name.ok_or_else(|| AppError::not_found("stem"))?, &method, &headers).await
}
/// 這份錄音和歌曲差多少，不必自己拖曳對齊。
pub async fn delay(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<TakeDelay>> {
    let p = listenable(&app, &auth, id).await?;
    let meta = need_voice(&p)?;
    let raw = recording_file(&app, &p.id).await?;
    let s = sung(&app, &p).await?.ok_or_else(|| AppError::not_found("song"))?;
    let t = song_of(&app, s, meta)?;
    let _one = app.rendering.acquire().await.map_err(AppError::internal)?;
    let cancel = CancellationToken::new();
    let _stop = cancel.clone().drop_guard();
    Ok(Json(app.services.takes.delay(t, raw, cancel).await?))
}
#[derive(serde::Serialize)]
pub struct Mixed {
    download_url: String,
}
/// 剪輯最短的長度。
const MIN_CUT: f64 = 1000.0;
/// 要歌曲的哪一段；整首時是 None，和沒有給範圍共用同一個暫存。
fn cut_of(m: &TakeMix, duration: f64) -> ApiResult<Option<MixCut>> {
    let (from, to) = (m.start_ms.unwrap_or(0.0), m.end_ms.unwrap_or(duration));
    // 瀏覽器量到的長度可能多幾毫秒。
    if !(from.is_finite() && to.is_finite() && from >= 0.0 && to <= duration + 1000.0) {
        return Err(AppError::invalid("the range is outside the song"));
    }
    let to = to.min(duration);
    if from <= 0.0 && to >= duration {
        return Ok(None);
    }
    if to - from < MIN_CUT {
        return Err(AppError::invalid("the range is too short"));
    }
    let fade = |f: f32| if f.is_finite() { f.clamp(0.0, 5000.0) } else { 0.0 };
    Ok(Some(MixCut { from, to, fade_in: fade(m.fade_in_ms), fade_out: fade(m.fade_out_ms) }))
}
pub async fn mix(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Body(m): Body<TakeMix>,
) -> ApiResult<Json<Mixed>> {
    let p = listenable(&app, &auth, id).await?;
    let list = all(&app, &p).await?;
    let s = sung(&app, &p).await?.ok_or_else(|| AppError::not_found("song"))?;
    let meta = need_voice(&p).or_else(|e| list.iter().find_map(|p| p.voice.clone()).ok_or(e))?;
    let gain = |g: f32| if g.is_finite() { g.clamp(0.0, 8.0) } else { 0.0 };
    let (windows, fill) = timing(Some(&s), &list);
    let mut voices = vec![];
    for v in m.voices.iter().take(16) {
        let x = list
            .iter()
            .find(|p| p.id == v.performance_id)
            .ok_or_else(|| AppError::invalid("not the same take"))?;
        // 速度不同的錄音無法和這份伴奏對齊。
        let Some(own) = x.voice.as_ref().filter(|x| x.rate == meta.rate) else { continue };
        if gain(v.gain) <= 0.0 {
            continue;
        }
        voices.push(VoicePart {
            raw: recording_file(&app, &x.id).await?,
            fx: v.fx.clone().or_else(|| own.fx.clone()).unwrap_or_default().clamped(),
            gain: gain(v.gain),
            delay_ms: if v.delay_ms.is_finite() { v.delay_ms.clamp(-500.0, 500.0) } else { 0.0 },
            windows: windows(x),
            keys: own.keys.clone(),
        });
    }
    let plan = MixPlan {
        instrumental: gain(m.instrumental),
        backing: gain(m.backing),
        lead: gain(m.lead),
        fill: if m.fill { fill } else { vec![] },
        voices,
        format: m.format,
        cut: cut_of(&m, s.song.duration_ms as f64)?,
    };
    let what = format!(
        "mix {} {} {plan:?}",
        serde_json::to_string(&s.song.stems)?,
        serde_json::to_string(&(meta.rate, &meta.keys))?
    );
    let (t, svc) = (song_of(&app, s, meta)?, app.services.takes.clone());
    let ext = match m.format {
        TakeFormat::M4a => "m4a",
        TakeFormat::Flac => "flac",
    };
    let files: Vec<PathBuf> =
        sources(&t).into_iter().chain(plan.voices.iter().map(|v| v.raw.clone())).collect();
    let name = cached(&app, &key(&p), &what, &files, ext, |out, stop| async move {
        svc.mix(t, plan, out, stop).await?;
        Ok(true)
    })
    .await?
    .ok_or_else(|| AppError::not_found("mix"))?;
    Ok(Json(Mixed {
        download_url: format!(
            "/api/v1/performances/{}/mixes/{}",
            p.id,
            name.rsplit_once('~').map_or(name.as_str(), |x| x.1)
        ),
    }))
}
pub async fn mixed(
    State(app): State<AppState>,
    auth: Auth,
    Path((id, file)): Path<(String, String)>,
    method: Method,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let p = listenable(&app, &auth, id).await?;
    if !file
        .split_once('.')
        .is_some_and(|(n, e)| n.len() == 24 && crate::util::is_id(n) && matches!(e, "m4a" | "flac"))
    {
        return Err(AppError::not_found("mix"));
    }
    send(&app, format!("{}~{file}", key(&p)), &method, &headers).await
}
async fn send(
    app: &App,
    name: String,
    method: &Method,
    headers: &HeaderMap,
) -> ApiResult<Response> {
    let mime = files::media_mime(&name).unwrap_or("application/octet-stream");
    files::serve(&dir(app).join(&name), method, headers, mime, "private, no-cache").await
}
