//! Import events → index and broadcast; automatic queuing when an import finishes; native audio ↔
//! local room.
use crate::{
    library, playlists,
    recording::Recording,
    services::{AudioEvent, ImportEvent, StageLoad},
    state::{App, AppState},
    util::{new_id, now_ms},
};
use kara_core::*;
use std::sync::Arc;
use tokio::sync::broadcast::error::RecvError;

/// Writes the important changes of an import job into playlists. Progress updates are very
/// frequent, so write only when a song is obtained or the state changes.
pub async fn update_lists(app: &Arc<App>, j: &ImportJob) {
    {
        let mut g = app.list_jobs.lock().unwrap_or_else(|e| e.into_inner());
        let Some(old) = g.get_mut(&j.id) else { return };
        let new = (j.song_id.clone(), j.state);
        if *old == new {
            return;
        }
        *old = new;
        if matches!(j.state, JobState::Done | JobState::Cancelled) {
            g.remove(&j.id);
        }
    }
    let job = j.clone();
    match app.db.write(move |c| playlists::job_changed(c, &job)).await {
        Ok(lists) => {
            for l in lists {
                app.playlist_changed(&l);
            }
        }
        Err(e) => tracing::error!("playlist items: {e}"),
    }
}
async fn catch_up(app: &Arc<App>) {
    for j in app.services.imports.jobs().await {
        update_lists(app, &j).await;
    }
    enqueue_ready(app).await;
}
async fn enqueue_ready(app: &Arc<App>) {
    let jobs: Vec<Id> = app.waiting().keys().cloned().collect();
    for j in jobs {
        try_enqueue(app, &j).await;
    }
}
/// A failed import retried after this long is no longer queued automatically: the people from then
/// have mostly left.
const KEEP_FAILED_MS: f64 = 43_200_000.0;
/// Removes registrations that will never complete.
pub async fn prune_waiting(app: &Arc<App>, now: f64) {
    let before: Vec<Id> = app.waiting().keys().cloned().collect();
    if before.is_empty() {
        return;
    }
    let jobs = app.services.imports.jobs().await;
    // No jobs are visible when the import program has not started.
    if jobs.is_empty() {
        return;
    }
    {
        let mut w = app.waiting();
        for id in before {
            let state = jobs.iter().find(|j| j.id == id).map(|j| j.state);
            // The place is removed by `tidy_preparing`.
            if state.is_none() {
                w.remove(&id);
            } else if state == Some(JobState::Failed)
                && let Some(l) = w.get_mut(&id)
            {
                l.retain(|x| now - x.since < KEEP_FAILED_MS);
            }
        }
        w.retain(|_, l| !l.is_empty());
    }
    app.save_waiting().await;
}

pub async fn imports(app: AppState) {
    let mut rx = app.services.imports.subscribe();
    // Items not finished before the last shutdown
    match app.db.read(playlists::open_jobs).await {
        Ok(v) => app
            .list_jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend(v.into_iter().map(|j| (j.id, (j.song_id, j.state)))),
        Err(e) => tracing::error!("playlist items: {e}"),
    }
    catch_up(&app).await;
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(20));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        let e = tokio::select! { _ = app.shutdown.cancelled() => return, _ = tick.tick() => { enqueue_ready(&app).await; tidy_preparing(&app, now_ms()).await; continue } e = rx.recv() => e };
        match e {
            Ok(ImportEvent::Job(j)) => {
                let running = crate::services::active(&j);
                let id = j.id.clone();
                if !running {
                    let i = id.clone();
                    if let Err(e) =
                        app.db.write(move |c| crate::compute::share::finished(c, &i)).await
                    {
                        tracing::warn!("compute job: {e}");
                    }
                }
                update_lists(&app, &j).await;
                if j.state == JobState::Done {
                    crate::api::uploads::used(&app, &id).await;
                }
                // Send new songs to the song library as soon as possible.
                if j.state == JobState::Done && app.remote.library_host().is_some() {
                    app.remote.library.poke.notify_one();
                }
                app.rooms.broadcast_job(*j, running);
                try_enqueue(&app, &id).await;
            }
            Ok(ImportEvent::SongChanged(id)) => {
                match library::reindex(&app.db, &app.library(), &id).await {
                    Ok(Some(s)) => app.song_changed(&s),
                    Ok(None) => app.song_removed(&id),
                    Err(e) => tracing::warn!("reindex {id}: {e}"),
                }
                enqueue_ready(&app).await;
            }
            Ok(ImportEvent::PlaylistChanged(id)) => app.playlist_changed(&id),
            // Progress missed while lagging does not matter, but songs may have finished, so scan
            // once again.
            Err(RecvError::Lagged(n)) => {
                tracing::warn!("missed {n} import events");
                if let Err(e) = app.scan_library(false).await {
                    tracing::warn!("scan: {e}");
                }
                catch_up(&app).await;
            }
            Err(RecvError::Closed) => return,
        }
    }
}
/// If it still cannot be sung after waiting this long (e.g. another program occupies the graphics
/// card), queue it with the original song first, so that the song does not stay missing.
const PATIENCE_MS: f64 = 600_000.0;
/// Whether queuing it now will sing correctly: full mode needs the backing track separated and
/// lyrics to show, and simple mode needs the lyrics search to have run. Steps that cannot be done
/// are not waited for.
fn singable(j: &ImportJob, s: &Song) -> bool {
    let over = |x: Stage| {
        j.stages
            .iter()
            .find(|s| s.stage == x)
            .is_none_or(|s| !matches!(s.state, StageState::Pending | StageState::Running))
    };
    s.readiness.playable
        && (!crate::services::active(j)
            || match j.mode {
                ImportMode::Full => {
                    (s.readiness.stems || over(Stage::Separate))
                        && (s.readiness.lyrics || over(Stage::Align))
                }
                ImportMode::Simple => s.readiness.lyrics || over(Stage::Lyrics),
            })
}
/// Adds the song to the originally specified room as soon as it can be sung.
pub async fn try_enqueue(app: &Arc<App>, job: &str) {
    if !app.waiting().contains_key(job) {
        return;
    }
    let Some(j) = app.services.imports.jobs().await.into_iter().find(|j| j.id == job) else {
        return;
    };
    // Failed ones can be retried, so both the registration and the place must be kept.
    if j.state == JobState::Cancelled {
        app.waiting().remove(job);
        app.save_waiting().await;
        drop_places(app, job);
        return;
    }
    let have = match j.song_id.clone() {
        Some(id) => app.db.read(move |c| library::get(c, &id)).await.ok().flatten(),
        None => None,
    };
    let mut known = have.as_ref().map_or_else(
        || Some(unknown_song(&j)).filter(|_| j.library_song.is_none()),
        |s| Some(s.clone()),
    );
    // When the video information has not been read yet, the job name is just the link. Leaving it
    // empty means keeping what was written at the time of the request.
    if j.song_id.is_none()
        && let Some(k) = &mut known
    {
        k.title.clear();
    }
    let rooms: std::collections::HashSet<Id> =
        app.waiting().get(job).into_iter().flatten().map(|w| w.room.clone()).collect();
    if let Some(k) = known {
        for r in rooms.iter().filter_map(|r| app.rooms.by_id(r)) {
            r.lock().prepared(job, &k, j.state == JobState::Failed);
        }
    }
    let Some(s) = have else { return };
    let song = s.id.clone();
    let late =
        app.waiting().get(job).is_some_and(|l| l.iter().any(|w| now_ms() - w.since > PATIENCE_MS));
    if !(singable(&j, &s) || late && s.readiness.playable) {
        return;
    }
    let Some(list) = app.waiting().remove(job) else { return };
    for w in list {
        enqueue_for(app, w, &song).await;
    }
    app.save_waiting().await;
}
async fn enqueue_for(app: &Arc<App>, mut w: crate::state::Waiting, song: &str) {
    let Some(room) = app.rooms.by_id(&w.room) else { return };
    // The role may have changed during the import; use the current one.
    let id = w.who().cloned();
    let by = match id {
        Some(id) => {
            app.db.read(move |c| crate::profiles::get(c, &id)).await.ok().flatten().or(w.by)
        }
        None => None,
    };
    let trusted = w.trusted || by.as_ref().is_some_and(|b| b.role != Role::Guest);
    if by.as_ref().is_some_and(|b| room.lock().is_blocked(&b.id, now_ms())) {
        return;
    }
    if let Some(item) = &w.item {
        let id = song.to_string();
        let Ok(Some(s)) = app.db.read(move |c| library::get(c, &id)).await else { return };
        if let Err(e) = app.fill(&room, item, s).await {
            refused(&room, by.as_ref(), e);
        }
        return;
    }
    // People who left during the download can no longer sing; when nobody remains, the person who
    // requested it sings instead.
    {
        let g = room.lock();
        w.wish.singers.retain(|s| s.member_id.as_ref().is_none_or(|m| g.member(m).is_some()));
    }
    if let Err(e) = app.enqueue(&room, None, by.clone(), trusted, song, w.wish).await {
        refused(&room, by.as_ref(), e);
    }
}
fn refused(room: &crate::rooms::RoomCell, by: Option<&Profile>, e: crate::error::AppError) {
    tracing::info!("enqueue imported song: {e}");
    let Some(by) = by else { return };
    let g = room.lock();
    if let Some(m) = g.present(&by.id) {
        g.send_to(&m.id, &ServerMessage::Error { error: e.0 });
    }
}
/// A song that has not finished downloading is first shown with what the job knows.
pub fn unknown_song(j: &ImportJob) -> Song {
    Song {
        id: j.id.clone(),
        title: j.title.clone(),
        title_reading: None,
        artist: j.artist.clone(),
        artist_reading: None,
        album: None,
        year: None,
        lang: Lang::Unknown,
        duration_ms: 0,
        bpm: None,
        musical_key: None,
        tags: vec![],
        source: SourceRef {
            platform: Platform::Local,
            url: None,
            external_id: None,
            uploader: None,
        },
        stems: Default::default(),
        video: None,
        cover: None,
        color: None,
        preview_ms: 0,
        sections: vec![],
        range: None,
        difficulty: None,
        difficulty_parts: None,
        contour: None,
        parts: 1,
        readiness: Default::default(),
        quality: Default::default(),
        added_at: j.created_at,
        added_by: j.requested_by.clone(),
        play_count: 0,
        last_played_at: None,
        mode: j.mode,
        temporary: j.temporary,
        confirmed: true,
        away: false,
        duet: None,
        duet_model: None,
        hide_lyrics: false,
    }
}
/// The job was cancelled, so remove the places waiting for it in all rooms together.
pub fn drop_places(app: &Arc<App>, job: &str) {
    for r in app.rooms.all() {
        app.with_room(&r, |r, _, _| r.drop_preparing(|i| i.job_id.as_deref() == Some(job)));
    }
}
/// Stops preparing songs whose place was removed (ones just registered may not be in the queue yet,
/// so leave them for now); places without a registration (the job no longer exists) are removed
/// too.
pub async fn tidy_preparing(app: &Arc<App>, now: f64) {
    let all: Vec<(Id, Id, Id)> = app
        .waiting()
        .iter()
        .flat_map(|(j, l)| {
            l.iter()
                .filter(|w| now - w.since > 5000.0)
                .filter_map(|w| Some((j.clone(), w.room.clone(), w.item.clone()?)))
        })
        .collect();
    let gone: Vec<(Id, Id)> = all
        .into_iter()
        .filter(|(_, room, item)| app.rooms.by_id(room).is_none_or(|r| !r.lock().wants(item, now)))
        .map(|(j, _, i)| (j, i))
        .collect();
    if !gone.is_empty() {
        let idle: Vec<Id> = {
            let mut w = app.waiting();
            for (_, i) in &gone {
                w.retain(|_, l| {
                    l.retain(|w| w.item.as_ref() != Some(i));
                    !l.is_empty()
                });
            }
            gone.iter().map(|g| g.0.clone()).filter(|j| !w.contains_key(j)).collect()
        };
        app.save_waiting().await;
        // Songs to be kept in the library are finished anyway.
        for j in app
            .services
            .imports
            .jobs()
            .await
            .into_iter()
            .filter(|j| idle.contains(&j.id) && j.temporary && crate::services::active(j))
        {
            if let Err(e) = app.services.imports.cancel(&j.id).await {
                tracing::warn!("cancel {}: {e}", j.id);
            }
        }
    }
    let known: std::collections::HashSet<Id> =
        app.waiting().values().flatten().filter_map(|w| w.item.clone()).collect();
    for r in app.rooms.all() {
        let lost = r.lock().preparing().iter().any(|(i, _)| !known.contains(i));
        // Something just put into the queue whose registration is not yet seen cannot exist:
        // registration always comes first.
        if lost {
            app.with_room(&r, |r, _, _| r.drop_preparing(|i| !known.contains(&i.id)));
        }
    }
}

/// When the host plays with the native engine, the server itself is the stage: keep the engine in
/// step with the room state, and send engine events back to the room.
pub async fn native_audio(app: AppState) {
    let room = app.rooms.local().clone();
    let mut rx = app.services.audio.subscribe();
    let mut loaded: Option<Id> = None;
    // An item that failed to load; try again only when the user presses play.
    let mut failed: Option<Id> = None;
    let (mut sent, mut mics): (Option<Transport>, Vec<MicConfig>) = (None, vec![]);
    let (mut slots, mut plan): (Vec<SingerSlot>, Option<String>) = (vec![], None);
    let mut take = Recording::default();
    // The moment when the gap before singing ends and sound should start.
    let mut begin: Option<tokio::time::Instant> = None;
    // The chart the engine is using, and the song data at that time. A song can be sung first with
    // the pitch computed a little later; swap it in once ready.
    let (mut charted, mut song): (Option<Chart>, Option<Song>) = (None, None);
    if app.native_active() {
        let a = app.live_audio();
        if let Err(e) = app.services.audio.configure(&a).await {
            tracing::error!("native audio: {e}");
        }
        mics = a.mics;
    }
    loop {
        tokio::select! {
            _ = app.shutdown.cancelled() => { app.services.audio.close(); return }
            _ = tokio::time::sleep_until(begin.unwrap_or_else(tokio::time::Instant::now)), if begin.is_some() => { begin = None; room.poke.notify_one(); }
            _ = room.poke.notified() => {
                begin = None;
                if !app.native_active() { if loaded.take().is_some() { app.services.audio.stop(); } sent = None; continue; }
                let (current, mut transport, now_mics, phase) = { let g = room.lock(); (g.room.current.clone(), g.room.transport.clone(), g.room.mics.clone(), g.room.phase) };
                if now_mics != mics { update_mics(&*app.services.audio, &mics, &now_mics); mics = now_mics; }
                let Some(item) = current.filter(|_| phase != RoomPhase::Result) else {
                    if loaded.take().is_some() { app.services.audio.stop(); }
                    sent = None;
                    continue;
                };
                // The relay assignment was changed before singing, so the chart has to be reloaded.
                let divided = item.plan().map(str::to_string);
                if loaded.as_ref() != Some(&item.id) || (divided != plan && phase == RoomPhase::Ready) {
                    if failed.as_ref() == Some(&item.id) && !transport.playing { continue; }
                    failed = None;
                    loaded = Some(item.id.clone());
                    sent = None;
                    take.clear();
                    (slots, plan) = (item.singers.clone(), divided);
                    song = Some(item.song.clone());
                    let r = match stage_load(&app, &item).await {
                        Ok(l) => { charted = l.chart.clone(); room.lock().set_sings_at(&item.id, charted.as_ref()); app.services.audio.load(l).await }
                        Err(e) => Err(e),
                    };
                    if let Err(e) = r {
                        tracing::error!("load {}: {e}", item.song.id);
                        // The engine still holds the previous song; if not removed, it would play
                        // under the name of this one.
                        app.services.audio.stop();
                        loaded = None;
                        app.with_room(&room, |r, ctx, _| r.hold_for_load(&item.id, ctx.now));
                        failed = Some(item.id);
                        room.lock().broadcast(&ServerMessage::Error { error: e }, false, None);
                        continue;
                    }
                }
                if song.as_ref() != Some(&item.song) {
                    song = Some(item.song.clone());
                    // A song that already has pitch is not swapped midway, so the score does not
                    // restart.
                    if phase == RoomPhase::Ready || charted.as_ref().is_none_or(|c| c.notes.is_empty()) {
                        match stage_load(&app, &item).await {
                            Ok(l) if l.chart.is_some() && l.chart != charted => { charted = l.chart.clone(); room.lock().set_sings_at(&item.id, charted.as_ref()); app.services.audio.set_chart(l); }
                            Ok(_) => {}
                            Err(e) => tracing::warn!("chart of {}: {e}", item.song.id),
                        }
                    }
                }
                if item.singers != slots { app.services.audio.set_singers(&item.singers, app.settings().difficulty); slots = item.singers.clone(); }
                take.update(&app, &item);
                // Gap before singing: the engine stays at the beginning and plays when the time
                // comes.
                let ahead = -transport.position_at(now_ms());
                if ahead > 0.0 {
                    if transport.playing { begin = Some(tokio::time::Instant::now() + std::time::Duration::from_secs_f64(ahead / transport.rate as f64 / 1000.0)); }
                    (transport.playing, transport.position_ms) = (false, 0.0);
                }
                if sent.as_ref() != Some(&transport) { app.services.audio.set_transport(&transport); sent = Some(transport); }
            }
            e = rx.recv() => {
                let e = match e { Ok(e) => e, Err(RecvError::Lagged(_)) => continue, Err(RecvError::Closed) => return };
                if !app.native_active() { continue; }
                match e {
                    AudioEvent::Pitch { part, frames } => room.lock().broadcast(&ServerMessage::Pitch { member_id: None, part, frames }, true, None),
                    AudioEvent::Live(score) => room.lock().broadcast(&ServerMessage::Live { member_id: None, score }, true, None),
                    AudioEvent::Position { position_ms, playing } => {
                        let mut g = room.lock();
                        g.report_position(None, position_ms, playing, now_ms());
                        // The position reported by the engine itself does not need to be sent back
                        // to it.
                        if let Some(s) = &mut sent { (s.position_ms, s.at) = (g.room.transport.position_ms, g.room.transport.at); }
                    }
                    AudioEvent::Ended { scores, recording } => {
                        let (item, mics) = { let g = room.lock(); (g.room.current.clone().filter(|c| loaded.as_ref() == Some(&c.id)), g.room.mics.clone()) };
                        let takes = take.finish(&app, item.as_ref(), recording, &mics).await;
                        let list: Option<Vec<_>> = item.as_ref().map(|c| {
                            // Songs without scoring also need a record, so that recordings have
                            // somewhere to attach.
                            if scores.is_empty() && !takes.is_empty() { return c.singers.iter().map(|s| Performance { profile_id: s.profile.as_ref().map(|p| p.id.clone()), ..performance(&c.song, s.part, None) }).collect(); }
                            scores.into_iter().map(|s| Performance { profile_id: s.singer.and_then(|i| c.singers.get(i)?.profile.as_ref()).map(|p| p.id.clone()), ..performance(&c.song, s.part, Some(s.score)) }).collect()
                        });
                        let Some(list) = list else { app.drop_takes(takes).await; continue };
                        if let Err(e) = app.finished(&room, None, list, takes).await { tracing::error!("native result: {e}"); }
                    }
                    AudioEvent::Warning { message } => {
                        tracing::warn!("audio: {message}");
                        room.lock().broadcast(&ServerMessage::Error { error: ApiError::new(ErrorCode::UnsupportedFormat, message) }, false, None);
                    }
                    AudioEvent::Feedback { mic_id, active, hz, reduced_db } => {
                        if active { tracing::info!("feedback on {mic_id}: {hz:.0} Hz, reduced {reduced_db:.0} dB"); }
                        room.lock().feedback(&mic_id, active);
                    }
                    // A paused song does not resume automatically, so the speakers do not suddenly
                    // make sound; the user presses play.
                    AudioEvent::DeviceRestored { message } => { tracing::info!("{message}"); room.poke.notify_one(); }
                    AudioEvent::DeviceLost { message, pause } => {
                        tracing::error!("audio device lost: {message}");
                        if pause { app.with_room(&room, |r, ctx, _| r.pause_for_device(ctx.now)); }
                        room.lock().broadcast(&ServerMessage::Error { error: ApiError::new(ErrorCode::AudioDeviceUnavailable, message) }, false, None);
                    }
                }
            }
        }
    }
}
async fn stage_load(app: &AppState, item: &QueueItem) -> Result<StageLoad, ApiError> {
    let dir = library::dir(&app.library(), &item.song.id).map_err(|e| e.0)?;
    let d = dir.clone();
    // The original vocal pitch only affects the expression score; skip it if unreadable.
    let (chart, f0) = tokio::task::spawn_blocking(move || {
        (
            library::read_json::<Chart>(&d.join("chart.json")),
            library::read_json::<F0Track>(&d.join("f0.json")).ok().flatten(),
        )
    })
    .await
    .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))?;
    let mut chart = chart.map_err(|e| e.0)?;
    if let (Some(c), Some(p)) = (&mut chart, item.plan()) {
        relay_chart(c, p);
    }
    let s = app.settings();
    Ok(StageLoad {
        item_id: item.id.clone(),
        song: item.song.clone(),
        dir,
        chart,
        singers: item.singers.clone(),
        relay: item.plan().is_some(),
        difficulty: s.difficulty,
        f0,
        scoring: s.features.scoring && item.scoring && item.song.mode == ImportMode::Full,
    })
}
/// Do not reopen the device when only effects or volume differ, so that sound is not interrupted
/// while dragging sliders.
fn update_mics(audio: &dyn crate::services::NativeAudio, old: &[MicConfig], new: &[MicConfig]) {
    let device = |v: &[MicConfig]| {
        v.iter()
            .map(|m| (m.id.clone(), m.device_id.clone(), m.channel, m.enabled))
            .collect::<Vec<_>>()
    };
    if device(old) != device(new) {
        return audio.set_mics(new);
    }
    for (o, n) in old.iter().zip(new) {
        if o.fx != n.fx {
            audio.set_mic_fx(&n.id, &n.fx);
        }
        if o.gain_db != n.gain_db {
            audio.set_mic_gain(&n.id, n.gain_db);
        }
    }
}
pub fn performance(song: &Song, part: Part, score: Option<ScoreResult>) -> Performance {
    Performance {
        id: new_id(),
        song_id: song.id.clone(),
        song_title: song.title.clone(),
        song_artist: song.artist.clone(),
        profile_id: None,
        part,
        key: 0,
        rate: 1.0,
        score,
        recording: None,
        room_id: None,
        partners: vec![],
        personal_best: false,
        sung_at: now_ms(),
        take: None,
        relay: None,
        voice: None,
    }
}

/// When settings used by other pages change, notify every connection to read again. The message
/// carries no content and is not sent for private settings; consecutive changes are merged into
/// one, and nothing is sent if a change is reverted.
pub async fn info(app: AppState) {
    let shown = |app: &App| {
        let s = app.settings();
        (
            crate::api::system::server_info(app),
            s.party.clone(),
            s.backgrounds.clone(),
            s.scenario,
            s.start,
        )
    };
    let mut last = shown(&app);
    loop {
        tokio::select! { _ = app.info.notified() => {} _ = app.shutdown.cancelled() => return }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let now = shown(&app);
        if now != last {
            last = now;
            app.rooms.broadcast(&ServerMessage::InfoChanged, false);
        }
    }
}
