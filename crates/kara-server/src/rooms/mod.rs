//! The room registry, operations that need the database, timers and saving. The rules themselves
//! are in `state`.
pub mod outbox;
pub mod state;

use crate::{
    badges, db,
    error::{ApiResult, AppError},
    library, performances, playlists, profiles,
    recording::Take,
    security::Peer,
    state::{App, Wish},
    util::{clean_text, new_id, now_ms, random_below},
};
use kara_core::*;
use rusqlite::params;
pub use state::Voices;
use state::{Ctx, Effect, ItemPrefs, Notes, RoomInner, Tuned};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, RwLock},
    time::Duration,
};
use tokio::sync::Notify;

const MAX_ROOMS: usize = 200;
const EMPTY_ROOM_MS: f64 = 600_000.0;
const CODE_DIGITS: usize = 6;

pub struct RoomCell {
    pub id: Id,
    pub is_local: bool,
    inner: Mutex<RoomInner>,
    /** For the native audio bridge: state may have changed */
    pub poke: Notify,
}
impl RoomCell {
    pub fn lock(&self) -> MutexGuard<'_, RoomInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}
#[derive(serde::Serialize, serde::Deserialize)]
struct Saved {
    name: String,
    mode: RoomMode,
    queue: Vec<QueueItem>,
    current: Option<QueueItem>,
    mix: Mix,
    fill_in: bool,
    prefs: HashMap<Id, ItemPrefs>,
    #[serde(default)]
    history: Vec<HistoryItem>,
    #[serde(default)]
    locked: bool,
    #[serde(default)]
    pinned: std::collections::HashSet<Id>,
    #[serde(default)]
    tuned: Option<(f32, bool)>,
    #[serde(default)]
    tuned_by: HashMap<String, Tuned>,
    #[serde(default)]
    tonight: Vec<Standing>,
}

#[derive(Debug, Clone)]
pub struct PhoneMicMember {
    pub member_id: Id,
    pub profile_id: Option<Id>,
    pub name: String,
}
pub struct Rooms {
    all: RwLock<HashMap<Id, Arc<RoomCell>>>,
    local: Arc<RoomCell>,
}

fn cell(r: RoomInner) -> Arc<RoomCell> {
    Arc::new(RoomCell {
        id: r.room.id.clone(),
        is_local: r.is_local,
        inner: Mutex::new(r),
        poke: Notify::new(),
    })
}

impl Rooms {
    /// Read back the previous rooms; create the local room if it does not exist.
    pub fn restore(db: &db::Db, settings: &AppSettings) -> ApiResult<Self> {
        let rows: Vec<(String, String, String, Option<String>, bool)> = db.read_sync(|c| {
            let mut s = c.prepare("SELECT id,code,json,creator,is_local FROM rooms")?;
            Ok(s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
                .collect::<Result<_, _>>()?)
        })?;
        let mut all = HashMap::new();
        let mut local = None;
        let mut taken: Vec<String> = rows.iter().map(|r| r.1.clone()).collect();
        for (id, mut code, json, creator, is_local) in rows {
            // Older versions' local room code had only 4 digits, which was too easy to guess.
            if code.len() < CODE_DIGITS {
                code = new_code(|c| taken.iter().any(|t| t == c));
                taken.push(code.clone());
            }
            let Ok(s) = serde_json::from_str::<Saved>(&json) else {
                tracing::warn!("room {code}: unreadable, skipped");
                continue;
            };
            let mut r = RoomInner::new(
                id,
                code,
                s.name,
                s.mode,
                is_local,
                creator,
                if is_local { settings.active_mics().to_vec() } else { vec![] },
            );
            r.room.transport.mix = s.mix;
            r.room.transport.fill_in = s.fill_in;
            r.prefs = s.prefs;
            r.pinned = s.pinned;
            r.tuned = s.tuned;
            r.tuned_by = s.tuned_by;
            (r.before, r.room.tonight) = (s.tonight.clone(), s.tonight);
            r.restore(s.queue, s.current, s.history, s.locked);
            r.empty_since = Some(now_ms());
            let c = cell(r);
            if is_local {
                local = Some(c.clone());
            }
            all.insert(c.id.clone(), c);
        }
        let local = match local {
            Some(l) => l,
            None => {
                let l = cell(RoomInner::new(
                    new_id(),
                    new_code(|c| taken.iter().any(|t| t == c)),
                    "This host".into(),
                    RoomMode::Local,
                    true,
                    None,
                    settings.active_mics().to_vec(),
                ));
                all.insert(l.id.clone(), l.clone());
                l
            }
        };
        Ok(Self { all: RwLock::new(all), local })
    }
    pub fn local(&self) -> &Arc<RoomCell> {
        &self.local
    }
    pub fn all(&self) -> Vec<Arc<RoomCell>> {
        self.all.read().unwrap_or_else(|e| e.into_inner()).values().cloned().collect()
    }
    pub fn by_id(&self, id: &str) -> Option<Arc<RoomCell>> {
        self.all.read().unwrap_or_else(|e| e.into_inner()).get(id).cloned()
    }
    /// When the room code is typed by a user, always use `App::room_by_code` instead.
    fn by_code(&self, code: &str) -> Option<Arc<RoomCell>> {
        self.all
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .find(|r| r.lock().room.code == code)
            .cloned()
    }
    /// Replace the local room's code.
    fn renew(&self, r: &RoomCell) {
        let all = self.all.write().unwrap_or_else(|e| e.into_inner());
        let code = new_code(|c| {
            all.values().any(|x| {
                let g = x.lock();
                g.room.code == c || g.old_codes.iter().any(|o| o == c)
            })
        });
        r.lock().set_code(code);
    }
    pub fn create(&self, name: &str, mode: RoomMode, creator: Id) -> ApiResult<Arc<RoomCell>> {
        let mut all = self.all.write().unwrap_or_else(|e| e.into_inner());
        if all.len() >= MAX_ROOMS {
            return Err(AppError::new(ErrorCode::RoomLimit, "too many rooms"));
        }
        if all.values().filter(|r| r.lock().creator.as_ref() == Some(&creator)).count() >= 5 {
            return Err(AppError::new(ErrorCode::RoomLimit, "too many rooms for this profile"));
        }
        let code = new_code(|c| all.values().any(|r| r.lock().room.code == c));
        let mut inner =
            RoomInner::new(new_id(), code, name.into(), mode, false, Some(creator), vec![]);
        inner.empty_since = Some(now_ms());
        let c = cell(inner);
        all.insert(c.id.clone(), c.clone());
        Ok(c)
    }
    pub fn remove(&self, id: &str) {
        if id == self.local.id {
            return;
        }
        if let Some(r) = self.all.write().unwrap_or_else(|e| e.into_inner()).remove(id) {
            r.lock().close_all();
        }
    }
    /// Send to everyone in every room.
    pub fn broadcast(&self, m: &ServerMessage, lossy: bool) {
        for r in self.all() {
            r.lock().broadcast(m, lossy, None);
        }
    }
    /// Import progress. Content awaiting review is sent only to those who can see it.
    pub fn broadcast_job(&self, j: ImportJob, lossy: bool) {
        if j.review.is_none() && j.asks_name.is_none() {
            return self.broadcast(&ServerMessage::Job { job: j }, lossy);
        }
        for r in self.all() {
            r.lock().broadcast_job(&j, lossy);
        }
    }
}
fn new_code(taken: impl Fn(&str) -> bool) -> String {
    let lo = 10u32.pow(CODE_DIGITS as u32 - 1);
    loop {
        let c = (lo + random_below(9 * lo)).to_string();
        if !taken(&c) {
            return c;
        }
    }
}

impl App {
    /// Look up by room code. The try is counted before the lookup, so after too many guesses even a
    /// correct one is useless; correct ones are not counted. `device` is a device that has joined
    /// before.
    /// Changing addresses also hits a total limit, counted separately for strangers and for those
    /// who have joined, so when strangers reach the limit, others can still get in.
    pub fn room_by_code(
        &self,
        peer: &Peer,
        profile: Option<&Profile>,
        device: Option<&str>,
        code: &str,
    ) -> ApiResult<Option<Arc<RoomCell>>> {
        let outside = peer.outside();
        let member = profile.is_some_and(|p| p.role != Role::Guest);
        let own = match (profile, device) {
            (Some(p), _) if peer.shared || (outside && member) => format!("room:id:{}", p.id),
            (None, Some(d)) if peer.shared => format!("room:device:{d}"),
            _ => format!("room:{}", peer.key()),
        };
        let all = if !outside || member {
            None
        } else if profile.is_some() || device.is_some() {
            Some("room:known")
        } else {
            Some("room:outside")
        };
        if !peer.local {
            self.limiter.check(&own, 20, 60.0)?;
        }
        if let Some(a) = all {
            self.limiter.check(a, 600, 600.0)?;
        }
        let r = self.rooms.by_code(code);
        if r.is_some() {
            self.limiter.refund(&own);
            if let Some(a) = all {
                self.limiter.refund(a);
            }
        }
        Ok(r)
    }
    /// Replace the local room's code. Devices that joined before must also use the new code and no
    /// longer have their own allowance.
    pub async fn renew_code(self: &Arc<Self>, r: &Arc<RoomCell>) -> ApiResult<()> {
        self.limiter.check(&format!("code:{}", r.id), 10, 600.0)?;
        self.rooms.renew(r);
        self.save_rooms().await;
        self.db.write(|c| Ok(c.execute("DELETE FROM visitors", [])?)).await.map(drop)
    }
    /// Who may enter which room, shared by HTTP and WebSocket. `code` omitted or "local" is the
    /// local room; anything else is a room code.
    pub fn enter(
        &self,
        peer: &Peer,
        profile: Option<&Profile>,
        code: Option<&str>,
    ) -> ApiResult<Arc<RoomCell>> {
        let need_code = || AppError::new(ErrorCode::RoomCodeRequired, "room code required");
        let insider = peer.local || peer.lan || profile.is_some_and(|p| p.role != Role::Guest);
        let Some(code) = code.map(str::trim).filter(|c| !c.is_empty() && *c != "local") else {
            return if insider { Ok(self.rooms.local().clone()) } else { Err(need_code()) };
        };
        if !peer.local && profile.is_none() {
            return Err(AppError::unauthorized());
        }
        // The room id appears in performance records; knowing the id does not grant entry.
        if let Some(r) = self.rooms.by_id(code) {
            let mine = profile.is_some_and(|p| {
                p.role == Role::Owner || {
                    let g = r.lock();
                    g.creator.as_ref() == Some(&p.id)
                        || g.room.members.iter().any(|m| {
                            m.connected && m.profile.as_ref().is_some_and(|x| x.id == p.id)
                        })
                }
            });
            return if mine || peer.local || (r.is_local && insider) {
                Ok(r)
            } else {
                Err(need_code())
            };
        }
        self.room_by_code(peer, profile, None, code)?.ok_or_else(|| AppError::not_found("room"))
    }
    pub fn ctx(&self) -> Ctx {
        Ctx {
            now: now_ms(),
            party: self.settings().party.clone(),
            native: self.native_active(),
            scoring: self.settings().features.scoring,
            recording: self.settings().features.recording,
            notes: Default::default(),
            voices: self.voices.clone(),
            feedback_guard: self.settings().audio.feedback_guard,
            shared_mic: self.settings().audio.mic_wiring.is_some_and(MicWiring::shared),
        }
    }
    /// Update all rooms after settings change.
    pub fn sync_rooms(self: &Arc<Self>) {
        for r in self.rooms.all() {
            self.with_room(&r, |_, _, _| ());
        }
    }
    /// Run an action inside the lock, then handle the follow-ups that need the database.
    pub fn with_room<T>(
        self: &Arc<Self>,
        room: &Arc<RoomCell>,
        f: impl FnOnce(&mut RoomInner, &Ctx, &mut Vec<Effect>) -> T,
    ) -> T {
        self.with_notes(room, Notes::default(), f)
    }
    /// The data needed for assigning relay parts and deciding who to record. When `item` is
    /// omitted, covers all songs in this room not yet sung.
    async fn notes(
        &self,
        room: &RoomCell,
        item: Option<&str>,
        more: impl IntoIterator<Item = &SingerSlot>,
    ) -> Notes {
        let mut people: HashSet<Id> =
            more.into_iter().filter_map(|s| Some(s.profile.as_ref()?.id.clone())).collect();
        let mut songs: Vec<Song> = vec![];
        for i in {
            let g = room.lock();
            g.room
                .current
                .iter()
                .chain(&g.room.queue)
                .filter(|i| item.is_none_or(|x| x == i.id))
                .cloned()
                .collect::<Vec<_>>()
        } {
            people.extend(i.singers.iter().filter_map(|s| Some(s.profile.as_ref()?.id.clone())));
            // A song sung by one person needs no assignment; when a specific one is given, someone
            // may be about to be added.
            if (item.is_some() || i.singers.len() > 1 || room.is_local && i.relay.is_some())
                && !songs.iter().any(|s| s.id == i.song.id)
            {
                songs.push(i.song);
            }
        }
        Notes { outlines: self.outlines(songs).await, ..self.people(people).await }
    }
    /// The data needed to decide who to record.
    async fn people(&self, ids: impl IntoIterator<Item = Id>) -> Notes {
        let ids: HashSet<Id> = ids.into_iter().collect();
        Notes {
            agreed: self.agreed(ids.iter().cloned()).await,
            unknown: self.unknown(ids).await,
            ..Default::default()
        }
    }
    pub async fn outlines(&self, songs: Vec<Song>) -> HashMap<Id, Outline> {
        let lib = self.library();
        tokio::task::spawn_blocking(move || {
            songs
                .into_iter()
                .filter_map(|s| {
                    let c: Chart =
                        library::read_json(&library::dir(&lib, &s.id).ok()?.join("chart.json"))
                            .inspect_err(|e| tracing::warn!("chart {}: {}", s.id, e.0.message))
                            .ok()??;
                    Some((s.id, Outline::new(&c.lines, &s.sections)))
                })
                .collect()
        })
        .await
        .unwrap_or_default()
    }
    fn with_notes<T>(
        self: &Arc<Self>,
        room: &Arc<RoomCell>,
        notes: Notes,
        f: impl FnOnce(&mut RoomInner, &Ctx, &mut Vec<Effect>) -> T,
    ) -> T {
        let ctx = Ctx { notes: Arc::new(notes), ..self.ctx() };
        let mut fx = vec![];
        let out = {
            let mut g = room.lock();
            g.sync_settings(&ctx);
            let out = f(&mut g, &ctx, &mut fx);
            g.sync_round(&ctx, &mut fx);
            g.sync_fx(&ctx);
            out
        };
        if room.is_local {
            room.poke.notify_one();
        }
        for e in fx {
            let app = self.clone();
            let (id, whole) = match e {
                Effect::Played { song, whole } => (song, whole),
                Effect::Cast => {
                    let room = room.clone();
                    self.spawn(async move {
                        app.ask_recording(&room).await;
                    });
                    continue;
                }
            };
            self.spawn(async move {
                let song = id.clone();
                let r = app
                    .db
                    .write(move |c| {
                        if whole {
                            library::mark_played(c, &song)?;
                        }
                        library::get(c, &song)
                    })
                    .await;
                if let Ok(Some(s)) = r {
                    app.rooms.broadcast(&ServerMessage::SongUpdated { song: s }, false);
                }
            });
        }
        out
    }

    /// The list of people singing together changed: decide from each person's singing settings
    /// whether to record them.
    async fn ask_recording(self: &Arc<Self>, room: &Arc<RoomCell>) {
        let ids: Vec<Id> = room
            .lock()
            .room
            .current
            .iter()
            .flat_map(|c| &c.singers)
            .filter_map(|s| Some(s.profile.as_ref()?.id.clone()))
            .collect();
        let notes = self.people(ids).await;
        self.with_notes(room, notes, |r, ctx, _| r.consent(ctx));
    }
    pub async fn handle_command(
        self: &Arc<Self>,
        room: &Arc<RoomCell>,
        member: &str,
        m: ClientMessage,
    ) -> ApiResult<()> {
        room.lock().may_send(member, &m)?;
        match m {
            ClientMessage::RemoveMember { member_id } => {
                let who = room
                    .lock()
                    .member(&member_id)
                    .and_then(|m| m.profile.as_ref())
                    .map(|p| p.id.clone());
                self.with_room(room, |r, ctx, _| {
                    r.apply(member, ClientMessage::RemoveMember { member_id }, ctx)
                })?;
                // Songs they are still importing and about to queue automatically are cancelled
                // too.
                self.waiting().retain(|_, l| {
                    l.retain(|w| w.room != room.id || w.by.is_none() || w.who() != who.as_ref());
                    !l.is_empty()
                });
                self.save_waiting().await;
                if who.is_some() {
                    self.with_room(room, |r, _, _| {
                        r.drop_preparing(|i| i.requested_by.as_ref().map(|p| &p.id) == who.as_ref())
                    });
                }
                Ok(())
            }
            ClientMessage::Enqueue { song_id, key, next, singers, relay, record, reactions } => {
                self.enqueue(
                    room,
                    Some(member),
                    None,
                    false,
                    &song_id,
                    Wish { key, next, singers, relay, record, reactions, keep: false },
                )
                .await
            }
            ClientMessage::Finished { result } => {
                self.finished(room, Some(member), result, vec![]).await
            }
            ClientMessage::UpdateItem { item_id, key, rate, scoring, singers, reactions, keep } => {
                let singers = match singers {
                    Some(s) => Some(self.resolve_singers(room, s).await?),
                    None => None,
                };
                let notes = if singers.is_some() {
                    self.notes(room, Some(&item_id), singers.iter().flatten()).await
                } else {
                    Notes::default()
                };
                Ok(self.with_notes(room, notes, |r, ctx, _| {
                    r.apply(
                        member,
                        ClientMessage::UpdateItem {
                            item_id,
                            key,
                            rate,
                            scoring,
                            singers,
                            reactions,
                            keep,
                        },
                        ctx,
                    )
                })?)
            }
            ClientMessage::SetRelay { item_id, relay } => {
                let notes = self.notes(room, Some(&item_id), &[]).await;
                Ok(self.with_notes(room, notes, |r, ctx, _| {
                    r.apply(member, ClientMessage::SetRelay { item_id, relay }, ctx)
                })?)
            }
            m @ (ClientMessage::SingNow { .. } | ClientMessage::SetMode { .. }) => {
                let me: Vec<SingerSlot> = room
                    .lock()
                    .member(member)
                    .map(|m| SingerSlot {
                        part: Part::A,
                        profile: m.profile.clone(),
                        mic_id: None,
                        member_id: None,
                    })
                    .into_iter()
                    .collect();
                let notes = self.notes(room, None, &me).await;
                Ok(self.with_notes(room, notes, |r, ctx, _| r.apply(member, m, ctx))?)
            }
            m @ ClientMessage::SetRecord { .. } => {
                let ids: Vec<Id> = {
                    let g = room.lock();
                    g.room
                        .current
                        .iter()
                        .chain(&g.room.queue)
                        .flat_map(|i| &i.singers)
                        .filter_map(|s| Some(s.profile.as_ref()?.id.clone()))
                        .collect()
                };
                let notes = self.people(ids).await;
                Ok(self.with_notes(room, notes, |r, ctx, _| r.apply(member, m, ctx))?)
            }
            // The lyrics may have been edited while singing, so singing again requires reassigning.
            m @ ClientMessage::Restart if room.lock().room.phase == RoomPhase::Result => {
                let song = room
                    .lock()
                    .room
                    .current
                    .as_ref()
                    .filter(|c| c.relay.is_some())
                    .map(|c| c.song.clone());
                let notes = Notes {
                    outlines: self.outlines(song.into_iter().collect()).await,
                    ..Default::default()
                };
                Ok(self.with_notes(room, notes, |r, ctx, _| r.apply(member, m, ctx))?)
            }
            ClientMessage::EnqueuePlaylist { playlist_id, shuffle } => {
                self.enqueue_playlist(room, member, playlist_id, shuffle).await
            }
            ClientMessage::SaveQueue { name, history } => {
                self.save_queue(room, member, &name, history).await
            }
            ClientMessage::CloseRoom => {
                if !room.lock().may_close(member) {
                    return Err(AppError::forbidden("only the host can close an online room"));
                }
                self.close_room(room).await
            }
            ClientMessage::SetPhoneMic { mic_id, speaker, muted } => {
                room.lock().may_set_phone(member, &mic_id, speaker.is_some(), muted.is_some())?;
                // Change the screen only after the engine accepts.
                if speaker == Some(true) && self.settings().audio.monitoring() == MonitorMode::Off {
                    return Err(ApiError::new(
                        ErrorCode::FeatureDisabled,
                        "voices are not played on this host",
                    )
                    .into());
                }
                if let Some(on) = speaker {
                    self.services.audio.set_mic_speaker(&mic_id, on)?;
                }
                self.with_room(room, |r, _, _| r.set_phone(&mic_id, speaker, muted));
                Ok(())
            }
            ClientMessage::SetFeedbackGuard { on } => {
                self.with_room(room, |r, ctx, _| {
                    r.apply(member, ClientMessage::SetFeedbackGuard { on }, ctx)
                })?;
                if !room.is_local {
                    return Ok(());
                }
                let _guard = self.settings_lock.lock().await;
                self.save_mics();
                let mut s = (*self.settings()).clone();
                s.audio.feedback_guard = on;
                self.apply_settings(s).await
            }
            ClientMessage::AssignMic { mic_id, profile_id } => {
                if let Some(p) = &profile_id {
                    let known = room
                        .lock()
                        .room
                        .members
                        .iter()
                        .any(|m| m.profile.as_ref().is_some_and(|x| &x.id == p));
                    if !known {
                        let p = p.clone();
                        self.db.read(move |c| profiles::need(c, &p)).await?;
                    }
                }
                Ok(self.with_room(room, |r, ctx, _| {
                    r.apply(member, ClientMessage::AssignMic { mic_id, profile_id }, ctx)
                })?)
            }
            m => Ok(self.with_room(room, |r, ctx, _| r.apply(member, m, ctx))?),
        }
    }

    /// Close an online room and notify the people in it.
    pub async fn close_room(&self, room: &Arc<RoomCell>) -> ApiResult<()> {
        self.rooms.remove(&room.id);
        let id = room.id.clone();
        self.db
            .write(move |c| Ok(c.execute("DELETE FROM rooms WHERE id=?1", [id])?))
            .await
            .map(drop)
    }
    /// Phone microphone: find who it is in the local room by the reconnect key in `/ws?client=`.
    pub fn phone_mic_member(&self, client: &str) -> Option<PhoneMicMember> {
        if !(8..=128).contains(&client.len()) {
            return None;
        }
        let g = self.rooms.local().lock();
        let m = g.by_client(&crate::util::sha256_hex(client.as_bytes()))?;
        Some(PhoneMicMember {
            member_id: m.id.clone(),
            profile_id: m.profile.as_ref().map(|p| p.id.clone()),
            name: m.profile.as_ref().map(|p| p.name.clone()).unwrap_or_default(),
        })
    }
    pub fn attach_phone_mic(self: &Arc<Self>, member: &str) -> ApiResult<MicConfig> {
        Ok(self.with_room(self.rooms.local(), |r, _, _| r.attach_phone(member))?)
    }
    /// Latency and connection quality reported by the phone. At most once per second.
    pub fn report_phone_mic(self: &Arc<Self>, member: &str, latency_ms: f32, weak: bool) {
        self.with_room(self.rooms.local(), |r, _, _| r.report_phone(member, latency_ms, weak));
    }
    pub fn detach_phone_mic(self: &Arc<Self>, member: &str) {
        self.with_room(self.rooms.local(), |r, _, _| r.detach_phone(member));
    }

    /// The client only specifies who; names, levels and the rest always come from the server's
    /// data.
    async fn resolve_singers(
        self: &Arc<Self>,
        room: &Arc<RoomCell>,
        singers: Vec<SingerSlot>,
    ) -> ApiResult<Vec<SingerSlot>> {
        if singers.len() > 8 {
            return Err(AppError::invalid("too many singers"));
        }
        let mut out = vec![];
        for mut s in singers {
            let by_member = s.member_id.as_ref().and_then(|m| room.lock().member(m).cloned());
            if s.member_id.is_some() && by_member.is_none() {
                return Err(AppError::not_found("member"));
            }
            let id = s.profile.as_ref().map(|p| p.id.clone());
            s.profile = match id {
                Some(id) => {
                    let present = room
                        .lock()
                        .room
                        .members
                        .iter()
                        .find_map(|m| m.profile.clone().filter(|p| p.id == id));
                    let row = self.db.read(move |c| profiles::get(c, &id)).await?;
                    let p = row.or(present).ok_or_else(|| AppError::not_found("profile"))?;
                    if p.role == Role::Guest {
                        let id = p.id.clone();
                        self.db.write(move |c| profiles::touch_local_guest(c, &id)).await?;
                    }
                    Some(p)
                }
                None => by_member.and_then(|m| m.profile),
            };
            if let Some(m) = &s.mic_id
                && !room.lock().room.mics.iter().any(|x| &x.id == m)
            {
                return Err(AppError::not_found("microphone"));
            }
            out.push(s);
        }
        Ok(out)
    }

    /// Request a song. `member` is a person in the room; automatic requests after an import
    /// finishes use `profile` instead, and `trusted` means guest restrictions do not apply.
    #[allow(clippy::too_many_arguments)]
    pub async fn enqueue(
        self: &Arc<Self>,
        room: &Arc<RoomCell>,
        member: Option<&str>,
        profile: Option<Profile>,
        trusted: bool,
        song_id: &str,
        w: Wish,
    ) -> ApiResult<()> {
        let me = match member {
            Some(m) => room.lock().member(m).cloned(),
            None => None,
        };
        if member.is_some() {
            let Some(m) = &me else { return Err(AppError::unauthorized()) };
            if m.kind == ClientKind::Viewer {
                return Err(AppError::forbidden("viewers cannot queue songs"));
            }
        }
        let id = song_id.to_string();
        let song = self.db.read(move |c| library::need(c, &id)).await?;
        if song.away {
            // Songs that are too long need not be downloaded.
            self.settings().party.check_length(
                profile.as_ref().or(me.as_ref().and_then(|m| m.profile.as_ref())),
                song.duration_ms,
            )?;
            return self.fetch_first(room, me, profile, trusted, song, w).await;
        }
        if !song.readiness.playable {
            return Err(AppError::new(ErrorCode::SongNotReady, "song is not ready to play"));
        }
        let by = profile.or(me.as_ref().and_then(|m| m.profile.clone()));
        let next = w.next;
        let (item, prefs, notes) = self.make_item(room, me.as_ref(), by, song, w).await?;
        let by = member.map(str::to_string).or_else(|| {
            item.requested_by
                .as_ref()
                .and_then(|p| room.lock().present(&p.id).map(|m| m.id.clone()))
        });
        Ok(self.with_notes(room, notes, |r, ctx, _| {
            r.enqueue(by.as_deref(), trusted, item, prefs, next, ctx)
        })?)
    }
    async fn make_item(
        self: &Arc<Self>,
        room: &Arc<RoomCell>,
        me: Option<&Member>,
        by: Option<Profile>,
        song: Song,
        w: Wish,
    ) -> ApiResult<(QueueItem, ItemPrefs, Notes)> {
        let Wish { key, next: _, singers, relay, record, reactions, keep } = w;
        let singers = if singers.is_empty() {
            vec![SingerSlot {
                part: Part::A,
                profile: by.clone(),
                mic_id: None,
                member_id: me.map(|m| m.id.clone()),
            }]
        } else {
            self.resolve_singers(room, singers).await?
        };
        // Personal preferences and vocal range apply only to solos.
        let taste = self
            .taste(match &singers[..] {
                [SingerSlot { profile, .. }] => profile.as_ref(),
                _ => None,
            })
            .await?;
        let (mut item, mut prefs) = taste.item(song, by, singers, key);
        item.relay = relay;
        item.reactions = reactions.unwrap_or(true);
        item.keep = keep && item.song.temporary;
        if let Some(on) = record {
            (item.record, prefs.record_set) = (on && self.settings().features.recording, true);
        }
        // Online rooms may default to relay, so two or more people require preparing it.
        let outlines = if item.singers.len() > 1 {
            self.outlines(vec![item.song.clone()]).await
        } else {
            Default::default()
        };
        let notes = Notes {
            outlines,
            ..self
                .people(item.singers.iter().filter_map(|s| Some(s.profile.as_ref()?.id.clone())))
                .await
        };
        Ok((item, prefs, notes))
    }
    /// The song still needs preparing: hold a place in the queue first and register it in
    /// `waiting`. The rules are the same as for requesting a song directly.
    /// The same person already waiting on the same job does not take two places.
    #[allow(clippy::too_many_arguments)]
    pub async fn reserve(
        self: &Arc<Self>,
        room: &Arc<RoomCell>,
        me: Option<&Member>,
        by: Option<Profile>,
        trusted: bool,
        job: &ImportJob,
        song: Song,
        wish: Wish,
    ) -> ApiResult<()> {
        let who = by.as_ref().map(|p| p.id.clone());
        let mine = |w: &crate::state::Waiting| w.room == room.id && w.who() == who.as_ref();
        // There is no telling whether people who are not signed in are the same person, so each
        // counts separately.
        let had: Vec<Id> = self
            .waiting()
            .get(&job.id)
            .into_iter()
            .flatten()
            .filter(|w| who.is_some() && mine(w))
            .filter_map(|w| w.item.clone())
            .collect();
        let placed = {
            let g = room.lock();
            had.iter().any(|i| g.queued(i))
        };
        if placed {
            return Ok(());
        }
        let next = wish.next;
        let (mut item, prefs, notes) =
            self.make_item(room, me, by.clone(), song, wish.clone()).await?;
        item.job_id = Some(job.id.clone());
        let id = item.id.clone();
        {
            let mut g = self.waiting();
            let l = g.entry(job.id.clone()).or_default();
            if who.is_some() {
                l.retain(|w| !mine(w));
            }
            l.push(crate::state::Waiting {
                room: room.id.clone(),
                by: by.clone(),
                trusted,
                since: now_ms(),
                item: Some(id.clone()),
                wish,
            });
        }
        let member = me
            .map(|m| m.id.clone())
            .or_else(|| who.as_ref().and_then(|p| room.lock().present(p).map(|m| m.id.clone())));
        // They may have just been removed from the room while this was being sent.
        let r = if who.as_ref().is_some_and(|w| room.lock().is_blocked(w, now_ms())) {
            Err(AppError::forbidden("removed from the room"))
        } else {
            self.with_notes(room, notes, |r, ctx, _| {
                r.enqueue(member.as_deref(), trusted, item, prefs, next, ctx)
            })
            .map_err(Into::into)
        };
        if r.is_err() {
            self.waiting().retain(|_, l| {
                l.retain(|w| w.item.as_ref() != Some(&id));
                !l.is_empty()
            });
        }
        self.save_waiting().await;
        r?;
        // The job may have finished before it was registered (for example when the library already
        // has the same song).
        crate::events::try_enqueue(self, &job.id).await;
        Ok(())
    }
    /// The song holding a place is ready to sing. If the place is gone, do nothing.
    pub async fn fill(
        self: &Arc<Self>,
        room: &Arc<RoomCell>,
        item: &str,
        song: Song,
    ) -> ApiResult<()> {
        let singers: Vec<SingerSlot> = {
            let g = room.lock();
            g.room
                .queue
                .iter()
                .find(|i| i.id == item)
                .map(|i| i.singers.clone())
                .unwrap_or_default()
        };
        let outlines = if singers.len() > 1 {
            self.outlines(vec![song.clone()]).await
        } else {
            Default::default()
        };
        let notes = Notes {
            outlines,
            ..self.people(singers.iter().filter_map(|s| Some(s.profile.as_ref()?.id.clone()))).await
        };
        self.with_notes(room, notes, |r, ctx, _| r.fill(item, song, ctx))?;
        Ok(())
    }
    /// The song is still on a library host: download it first, then add it. The rules are the same
    /// as for requesting it directly; check once up front so nothing is downloaded for nothing.
    /// It returns to `enqueue` when done, so the type here has to be spelled out.
    fn fetch_first<'a>(
        self: &'a Arc<Self>,
        room: &'a Arc<RoomCell>,
        me: Option<Member>,
        profile: Option<Profile>,
        trusted: bool,
        song: Song,
        wish: Wish,
    ) -> futures_util::future::BoxFuture<'a, ApiResult<()>> {
        Box::pin(async move {
            let by = profile.or(me.as_ref().and_then(|m| m.profile.clone()));
            let who = by.as_ref().map(|p| p.id.clone());
            room.lock().may_queue(
                me.as_ref().map(|m| m.id.as_str()),
                trusted,
                by.as_ref(),
                0,
                &self.ctx(),
            )?;
            let job = self
                .services
                .imports
                .submit(crate::compute::library::request(&song.id), who)
                .await?;
            self.reserve(room, me.as_ref(), by, trusted, &job, song, wish).await
        })
    }
    async fn taste(&self, p: Option<&Profile>) -> ApiResult<Taste> {
        let s = self.settings();
        let scoring = s.features.scoring;
        let Some(p) = p.filter(|p| p.role != Role::Guest) else {
            return Ok(Taste { scoring, ..Default::default() });
        };
        let (id, ui) = (p.id.clone(), s.ui.clone());
        let singer = self.db.read(move |c| Ok(profiles::me(c, &id, &ui)?.singer)).await?;
        Ok(Taste {
            prefs: ItemPrefs {
                guide: Some(singer.guide_level.clamp(0.0, 1.5)),
                fill_in: Some(singer.fill_in),
                ..Default::default()
            },
            scoring,
        })
    }
    async fn enqueue_playlist(
        self: &Arc<Self>,
        room: &Arc<RoomCell>,
        member: &str,
        id: Id,
        shuffle: bool,
    ) -> ApiResult<()> {
        let me = room.lock().member(member).cloned().ok_or_else(AppError::unauthorized)?;
        if me.kind == ClientKind::Viewer {
            return Err(AppError::forbidden("viewers cannot queue songs"));
        }
        let who = me.profile.clone();
        let list = self
            .db
            .read(move |c| {
                let l = playlists::get(c, &id)?;
                if !playlists::can_view(&l, who.as_ref()) {
                    return Err(AppError::not_found("playlist"));
                }
                Ok(l)
            })
            .await?;
        // Songs that are too long are skipped; it is an error only if all of them are too long.
        let party = self.settings().party.clone();
        let (count, mut list, mut long) = (list.items.len(), list, None);
        list.items.retain(|i| {
            match i.song.as_ref().map(|s| party.check_length(me.profile.as_ref(), s.duration_ms)) {
                Some(Err(e)) => {
                    long = Some(e);
                    false
                }
                _ => true,
            }
        });
        if count > 0
            && list.items.is_empty()
            && let Some(e) = long
        {
            return Err(e.into());
        }
        if shuffle {
            for i in (1..list.items.len()).rev() {
                list.items.swap(i, random_below(i as u32 + 1) as usize);
            }
        }
        // The owner sets how many songs can be added at once; songs still processing do not count.
        if let Some(n) = party.list_limit(me.profile.as_ref()) {
            list.items.retain(|i| i.song.as_ref().is_some_and(|s| s.away || s.readiness.playable));
            list.items.truncate(n as usize);
        }
        // Songs still on a library host are downloaded first and added as each one finishes.
        let away: Vec<(Song, Option<i8>)> = list
            .items
            .iter()
            .filter_map(|i| {
                Some((
                    i.song.as_ref().filter(|s| s.away)?.clone(),
                    i.key.map(|k| k.clamp(-12, 12) as i8),
                ))
            })
            .collect();
        let fetching = !away.is_empty();
        for (id, key) in away {
            self.fetch_first(
                room,
                Some(me.clone()),
                None,
                false,
                id,
                Wish { key, ..Default::default() },
            )
            .await?;
        }
        // Songs still processing are skipped; they can be added again once done.
        let songs: Vec<(Song, Option<i8>)> = list
            .items
            .into_iter()
            .filter_map(|i| {
                Some((
                    i.song.filter(|s| s.readiness.playable)?,
                    i.key.map(|k| k.clamp(-12, 12) as i8),
                ))
            })
            .collect();
        if songs.is_empty() && fetching {
            return Ok(());
        }
        if songs.is_empty() {
            return Err(AppError::new(
                ErrorCode::SongNotReady,
                "no song in this playlist is ready to play",
            ));
        }
        let taste = self.taste(me.profile.as_ref()).await?;
        let slot = SingerSlot {
            part: Part::A,
            profile: me.profile.clone(),
            mic_id: None,
            member_id: Some(me.id.clone()),
        };
        let items = songs
            .into_iter()
            .map(|(s, key)| taste.item(s, me.profile.clone(), vec![slot.clone()], key))
            .collect();
        let notes = self.people(me.profile.iter().map(|p| p.id.clone())).await;
        self.with_notes(room, notes, |r, ctx, _| r.enqueue_all(member, items, ctx))?;
        Ok(())
    }
    async fn save_queue(
        self: &Arc<Self>,
        room: &Arc<RoomCell>,
        member: &str,
        name: &str,
        history: bool,
    ) -> ApiResult<()> {
        let (me, mut songs): (_, Vec<(Id, i32)>) = {
            let g = room.lock();
            // When someone who cannot import saves a playlist, one-off requests are skipped:
            // putting them in a playlist would keep them in the library.
            let keep = g
                .member(member)
                .and_then(|m| m.profile.as_ref())
                .is_some_and(|p| crate::api::imports::may_keep(self, p));
            let pick = |i: &QueueItem| {
                (keep || !i.song.temporary).then(|| (i.song.id.clone(), i.key as i32))
            };
            // The history is newest first; saved as a playlist, it follows the order sung.
            (
                g.member(member).and_then(|m| m.profile.clone()),
                if history {
                    g.history.iter().rev().filter_map(|h| pick(&h.item)).collect()
                } else {
                    g.room.queue.iter().filter_map(pick).collect()
                },
            )
        };
        let me = me
            .filter(|p| p.role != Role::Guest)
            .ok_or_else(|| AppError::forbidden("log in to save playlists"))?;
        let mut seen = std::collections::HashSet::new();
        songs.retain(|s| seen.insert(s.0.clone()));
        if songs.is_empty() {
            return Err(AppError::conflict("there is nothing to save"));
        }
        let id = self.make_playlist(&me, name, songs).await?;
        self.playlist_changed(&id);
        Ok(())
    }
    /// Create a playlist and put songs in it. One-off request songs are kept in the library as a
    /// result.
    pub async fn make_playlist(
        self: &Arc<Self>,
        me: &Profile,
        name: &str,
        songs: Vec<(Id, i32)>,
    ) -> ApiResult<Id> {
        let (owner, name, ids) = (
            me.id.clone(),
            name.to_string(),
            songs.iter().map(|s| s.0.clone()).collect::<Vec<_>>(),
        );
        let id = self
            .db
            .write(move |c| {
                let id = playlists::create(c, &owner, &name, false, false)?;
                for (s, key) in songs {
                    playlists::add_song(c, &id, &s, (key != 0).then_some(key), &owner)?;
                }
                Ok(id)
            })
            .await?;
        for s in ids {
            crate::api::songs::keep(self, &s).await?;
        }
        Ok(id)
    }
    pub fn playlist_changed(&self, id: &str) {
        self.rooms.broadcast(&ServerMessage::PlaylistChanged { playlist_id: id.into() }, false);
    }

    /// Song finished: validate, write to the database, then publish.
    pub async fn finished(
        self: &Arc<Self>,
        room: &Arc<RoomCell>,
        member: Option<&str>,
        list: Vec<Performance>,
        recordings: Vec<Take>,
    ) -> ApiResult<()> {
        let empty = list.is_empty();
        if empty && room.lock().room.phase != RoomPhase::Singing {
            self.drop_takes(recordings).await;
            return Ok(());
        }
        let (item, list) =
            match self.with_room(room, |r, ctx, _| r.prepare_results(member, list, ctx)) {
                Ok(v) => v,
                Err(e) => {
                    self.drop_takes(recordings).await;
                    return Err(e.into());
                }
            };
        let mut done = vec![];
        // An account may be deleted while singing: recordings nobody can manage are not kept.
        let unknown = self.unknown(recordings.iter().flat_map(|t| t.people.iter().cloned())).await;
        let (recordings, gone): (Vec<_>, Vec<_>) =
            recordings.into_iter().partition(|t| t.people.is_disjoint(&unknown));
        self.drop_takes(gone).await;
        // This song is to be kept, or the owner chose to keep every song sung: keep it in the
        // library first so scores have a song to attach to. If that fails, treat it as a one-off
        // request.
        let mut once = item.song.temporary;
        if once && (item.keep || self.settings().party.keep_requests) {
            match crate::api::songs::keep(self, &item.song.id).await {
                Ok(()) => once = false,
                Err(e) => tracing::warn!("keep {}: {e}", item.song.id),
            }
        }
        if once {
            // One-off requests only show the score and keep no record.
            self.drop_takes(recordings).await;
            done = list;
        } else {
            // Unscored performances keep no record. People to be recorded are the exception: the
            // recording must be attached to a record, and that record has no score.
            let recorded: HashSet<Id> = if member.is_none() {
                recordings.iter().flat_map(|t| t.people.clone()).collect()
            } else {
                self.consent(&item, room.is_local).map(|c| c.people).unwrap_or_default()
            };
            let mut used = HashSet::new();
            for p in list {
                let own = p.profile_id.as_ref().filter(|i| recorded.contains(*i));
                if !item.scoring && own.is_none() {
                    continue;
                }
                let take = own.and_then(|i| recordings.iter().find(|t| t.people.contains(i)));
                used.extend(take.map(|t| t.file.clone()));
                done.push(self.record(p, take.map(|t| (t.file.clone(), t.meta.clone()))).await?);
            }
            self.drop_takes(recordings.into_iter().filter(|t| !used.contains(&t.file)).collect())
                .await;
        }
        self.with_room(room, |r, ctx, fx| r.commit_results(member, &item.id, done, ctx, fx));
        Ok(())
    }
    pub async fn drop_takes(&self, list: Vec<Take>) {
        for t in list {
            let _ = tokio::fs::remove_file(self.cfg.data_dir.join("recordings").join(t.file)).await;
        }
    }
    /// Write a score and notify of the profile change.
    /// `recording` is a file name inside the recordings folder and comes only from this host's
    /// audio engine.
    pub async fn record(
        self: &Arc<Self>,
        p: Performance,
        recording: Option<(String, VoiceMeta)>,
    ) -> ApiResult<Performance> {
        let (perf, profile, badges) = self
            .db
            .write(move |c| {
                let mut p = p;
                // A temporary guest without an account: the score stays on the song with no name
                // attached.
                let known = match &p.profile_id {
                    Some(id) => profiles::get(c, id)?.is_some(),
                    None => false,
                };
                let shown = p.profile_id.clone();
                if !known {
                    p.profile_id = None;
                }
                let mut kept = vec![];
                for x in std::mem::take(&mut p.partners) {
                    if profiles::get(c, &x)?.is_some() {
                        kept.push(x);
                    }
                }
                p.partners = kept;
                let song = library::need(c, &p.song_id)?;
                let mut r = performances::record(c, p, &song)?;
                if let Some((f, meta)) = recording {
                    performances::set_recording(c, &r.performance.id, &f, Some(&meta))?;
                    (r.performance.recording, r.performance.voice) =
                        (Some(performances::recording_url(&r.performance.id)), Some(meta));
                }
                let profile = match &r.performance.profile_id {
                    Some(id) => profiles::get(c, id)?,
                    None => None,
                };
                let badges = match &profile {
                    Some(p) if !r.badges.is_empty() => badges::list(c, &p.id)?
                        .into_iter()
                        .filter(|b| r.badges.contains(&b.id))
                        .collect(),
                    _ => vec![],
                };
                if !known {
                    r.performance.profile_id = shown;
                }
                Ok((r.performance, profile, badges))
            })
            .await?;
        if let Some(p) = profile {
            self.profile_changed(&p);
            // Scores without a room (solo practice) notify only the room the singer is in.
            let here = |r: &Arc<RoomCell>| match &perf.room_id {
                Some(id) => &r.id == id,
                None => r
                    .lock()
                    .room
                    .members
                    .iter()
                    .any(|m| m.connected && m.profile.as_ref().is_some_and(|x| x.id == p.id)),
            };
            for r in self.rooms.all().iter().filter(|r| here(r)) {
                for b in &badges {
                    r.lock().broadcast(
                        &ServerMessage::BadgeEarned { profile: p.clone(), badge: b.clone() },
                        false,
                        None,
                    );
                }
            }
        }
        Ok(perf)
    }
    pub fn profile_changed(self: &Arc<Self>, p: &Profile) {
        for r in self.rooms.all() {
            r.lock().profile_updated(p);
        }
    }
    pub fn song_changed(self: &Arc<Self>, s: &Song) {
        for r in self.rooms.all() {
            r.lock().song_updated(s);
            // The engine that is playing may not have this song's melody yet.
            r.poke.notify_one();
            // The lyrics may have changed, so the relay has to be reassigned to match.
            if r.lock().relays(&s.id) {
                let (app, s) = (self.clone(), s.clone());
                self.spawn(async move {
                    let notes = Notes {
                        outlines: app.outlines(vec![s.clone()]).await,
                        ..app.notes(&r, None, &[]).await
                    };
                    app.with_notes(&r, notes, |r, ctx, _| r.lyrics_changed(&s.id, ctx));
                });
            }
        }
        // New songs not yet reviewed are not part of the library; those in the queue were already
        // updated by the line above.
        if s.confirmed {
            self.rooms.broadcast(&ServerMessage::SongUpdated { song: s.clone() }, false);
        }
    }
    pub fn song_removed(self: &Arc<Self>, id: &str) {
        for r in self.rooms.all() {
            self.with_room(&r, |r, ctx, _| r.song_removed(id, ctx));
        }
        self.rooms.broadcast(&ServerMessage::SongRemoved { song_id: id.into() }, false);
    }

    /// Timer: advances the flow, cleans up disconnected clients, and saves every 2 seconds.
    pub async fn run_room_clock(self: Arc<Self>) {
        let mut every = tokio::time::interval(Duration::from_millis(100));
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut n = 0u64;
        let mut last = (now_ms(), std::time::Instant::now());
        let mut playing = false;
        loop {
            tokio::select! { _ = self.shutdown.cancelled() => break, _ = every.tick() => {} }
            n += 1;
            let now = (now_ms(), std::time::Instant::now());
            if let Some(gap) =
                state::clock_gap(now.0 - last.0, (now.1 - last.1).as_secs_f64() * 1000.0)
            {
                tracing::warn!(
                    "the clock jumped by {:.0} ms{}",
                    gap.shift,
                    if gap.slept { ", the computer was asleep" } else { "" }
                );
                for r in self.rooms.all() {
                    self.with_room(&r, |r, _, _| r.resync(last.0, now.0, gap));
                }
            }
            last = now;
            self.release_mics();
            if !self.settings().features.phone_remote {
                for r in self.rooms.all() {
                    r.lock().close_phones();
                }
            }
            for r in self.rooms.all() {
                let before = r.lock().room.revision;
                let ctx = self.ctx();
                let mut fx = vec![];
                r.lock().tick(&ctx, &mut fx);
                if !fx.is_empty() || r.lock().room.revision != before {
                    self.with_room(&r, |_, _, out| out.extend(fx));
                }
                let expired = {
                    let g = r.lock();
                    !g.is_local && g.empty_since.is_some_and(|t| ctx.now - t > EMPTY_ROOM_MS)
                };
                if expired && let Err(e) = self.close_room(&r).await {
                    tracing::warn!("remove room: {e}");
                }
            }
            let plays = {
                let g = self.rooms.local().lock();
                g.room.phase == RoomPhase::Singing && g.room.transport.playing
            };
            if plays != playing {
                playing = plays;
                self.rooms.broadcast(&ServerMessage::HostPlaying { playing }, false);
            }
            if n.is_multiple_of(20) {
                self.save_rooms().await;
                self.save_voices().await;
                if let Ok(_g) = self.settings_lock.try_lock() {
                    self.save_mics();
                }
            }
        }
        self.save_rooms().await;
        self.save_voices().await;
        let _g = self.settings_lock.lock().await;
        self.save_mics();
    }
    /// Write personal effects adjusted while singing to the database.
    pub async fn save_voices(&self) {
        let list = self.voices.take_dirty();
        if list.is_empty() {
            return;
        }
        let r = self
            .db
            .write(move |c| {
                for (id, fx) in list {
                    profiles::set_fx(c, &id, fx)?;
                }
                Ok(())
            })
            .await;
        if let Err(e) = r {
            tracing::error!("save microphone effects: {e}");
        }
    }
    /// Write the microphone effects and volumes adjusted in rooms to the settings file. The caller
    /// must hold `settings_lock`.
    pub fn save_mics(&self) {
        let list = {
            let mut g = self.rooms.local().lock();
            if !std::mem::take(&mut g.mics_dirty) {
                return;
            }
            g.base_mics()
        };
        self.store_mics(&list);
    }
    pub async fn save_rooms(self: &Arc<Self>) {
        let mut rows = vec![];
        for r in self.rooms.all() {
            let mut g = r.lock();
            if !std::mem::take(&mut g.dirty) {
                continue;
            }
            let q = &g.room;
            let s = Saved {
                name: q.name.clone(),
                mode: q.mode,
                queue: q.queue.clone(),
                current: q.current.clone().filter(|_| q.phase != RoomPhase::Result),
                mix: q.transport.mix.clone(),
                fill_in: q.transport.fill_in,
                prefs: g.prefs.clone(),
                history: g.history.clone(),
                locked: q.queue_locked,
                pinned: g.pinned.clone(),
                tuned: g.tuned,
                tuned_by: g.tuned_by.clone(),
                tonight: q.tonight.clone(),
            };
            match serde_json::to_string(&s) {
                Ok(j) => {
                    rows.push((q.id.clone(), q.code.clone(), j, g.creator.clone(), g.is_local))
                }
                Err(e) => tracing::error!("save room: {e}"),
            }
        }
        if rows.is_empty() {
            return;
        }
        let ids: Vec<Id> = rows.iter().map(|r| r.0.clone()).collect();
        let r = self.db.write(move |c| {
            for (id, code, json, creator, local) in rows {
                c.execute("INSERT INTO rooms(id,code,json,creator,is_local,updated_at) VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(id) DO UPDATE SET code=excluded.code,json=excluded.json,updated_at=excluded.updated_at", params![id, code, json, creator, local, now_ms()])?;
            }
            Ok(())
        }).await;
        if let Err(e) = r {
            tracing::error!("save rooms: {e}");
            // For example, the disk is full: save again next time without waiting for another
            // change to the queue.
            for r in ids.iter().filter_map(|i| self.rooms.by_id(i)) {
                r.lock().dirty = true;
            }
        }
    }
}

/// Habits of the person requesting: guide vocal volume and vocal assist.
#[derive(Default)]
struct Taste {
    prefs: ItemPrefs,
    /** The host has scoring on */
    scoring: bool,
}
impl Taste {
    fn item(
        &self,
        song: Song,
        by: Option<Profile>,
        singers: Vec<SingerSlot>,
        key: Option<i8>,
    ) -> (QueueItem, ItemPrefs) {
        let scoring = self.scoring && song.mode == ImportMode::Full;
        (
            QueueItem {
                id: new_id(),
                job_id: None,
                song,
                requested_by: by,
                singers,
                key: key.unwrap_or(0).clamp(-12, 12),
                rate: 1.0,
                scoring,
                added_at: now_ms(),
                relay: None,
                record: false,
                unrecorded: vec![],
                reactions: true,
                keep: false,
            },
            self.prefs.clone(),
        )
    }
}

pub fn room_name(s: &str) -> ApiResult<String> {
    let n = clean_text(s, 40);
    if n.is_empty() { Err(AppError::invalid("name must be 1-40 characters")) } else { Ok(n) }
}
