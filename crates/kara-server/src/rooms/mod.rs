//! 房間登記、需要資料庫的操作、定時器與存檔。規則本身在 `state`。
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
    /** 原生音訊橋接用：狀態可能有變 */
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
    /// 讀回上次的房間；本機房間不存在時建立一個。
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
            // 舊版的本機房號只有 4 位，太容易猜到。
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
                    "這台主機".into(),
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
    /// 房號由使用者輸入時，一律改用 `App::room_by_code`。
    fn by_code(&self, code: &str) -> Option<Arc<RoomCell>> {
        self.all
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .find(|r| r.lock().room.code == code)
            .cloned()
    }
    /// 換掉本機房間的房號。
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
    /// 送給所有房間的所有人。
    pub fn broadcast(&self, m: &ServerMessage, lossy: bool) {
        for r in self.all() {
            r.lock().broadcast(m, lossy, None);
        }
    }
    /// 匯入進度。要核對的內容只送給看得到的人。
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
    /// 以房號尋找。先計次再查，猜太多次後猜對也沒有用；猜對的不算。`device` 是以前加入過的裝置。
    ///
    /// 換位址也有總量，陌生人與加入過的人分開計算，所以陌生人猜到上限時，其他人仍然進得來。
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
    /// 換掉本機房間的房號。以前加入過的裝置也要用新的房號，不再有自己的額度。
    pub async fn renew_code(self: &Arc<Self>, r: &Arc<RoomCell>) -> ApiResult<()> {
        self.limiter.check(&format!("code:{}", r.id), 10, 600.0)?;
        self.rooms.renew(r);
        self.save_rooms().await;
        self.db.write(|c| Ok(c.execute("DELETE FROM visitors", [])?)).await.map(drop)
    }
    /// 誰可以進入哪個房間，HTTP 與 WebSocket 共用。`code` 省略或 "local" 是本機房間，其餘是房號。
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
        // 房間編號會出現在演唱紀錄裡，知道編號不代表可以進去。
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
    /// 在鎖內執行一個動作，再處理需要資料庫的後續。
    /// 設定改變後更新所有房間。
    pub fn sync_rooms(self: &Arc<Self>) {
        for r in self.rooms.all() {
            self.with_room(&r, |_, _, _| ());
        }
    }
    pub fn with_room<T>(
        self: &Arc<Self>,
        room: &Arc<RoomCell>,
        f: impl FnOnce(&mut RoomInner, &Ctx, &mut Vec<Effect>) -> T,
    ) -> T {
        self.with_notes(room, Notes::default(), f)
    }
    /// 分配接力與決定誰要錄音時需要的資料。`item` 省略時是這個房間裡所有還沒唱的歌。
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
            // 一個人唱的歌不必分配；指定某一首時可能正要加人。
            if (item.is_some() || i.singers.len() > 1 || room.is_local && i.relay.is_some())
                && !songs.iter().any(|s| s.id == i.song.id)
            {
                songs.push(i.song);
            }
        }
        Notes { outlines: self.outlines(songs).await, ..self.people(people).await }
    }
    /// 決定誰要錄音時需要的資料。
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
            let id = match e {
                Effect::Played(id) => id,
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
                        library::mark_played(c, &song)?;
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

    /// 一起唱的名單變了：依每個人的演唱設定決定錄不錄他。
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
                // 他還在匯入、準備自動點的歌也取消。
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
            // 唱的時候歌詞可能改過，再唱一次要重新分配。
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
                // 引擎接受了才改畫面。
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

    /// 關閉線上房間並通知裡面的人。
    pub async fn close_room(&self, room: &Arc<RoomCell>) -> ApiResult<()> {
        self.rooms.remove(&room.id);
        let id = room.id.clone();
        self.db
            .write(move |c| Ok(c.execute("DELETE FROM rooms WHERE id=?1", [id])?))
            .await
            .map(drop)
    }
    /// 手機麥克風：以 `/ws?client=` 的重連碼找出本機房間裡是誰。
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
    /// 手機回報的延遲與連線品質。每秒最多一次。
    pub fn report_phone_mic(self: &Arc<Self>, member: &str, latency_ms: f32, weak: bool) {
        self.with_room(self.rooms.local(), |r, _, _| r.report_phone(member, latency_ms, weak));
    }
    pub fn detach_phone_mic(self: &Arc<Self>, member: &str) {
        self.with_room(self.rooms.local(), |r, _, _| r.detach_phone(member));
    }

    /// 用戶端只指定「誰」，名稱、等級等一律用伺服器的資料。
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

    /// 點歌。`member` 是房間內的人；匯入完成自動點歌時改用 `profile`，`trusted` 表示不受訪客的限制。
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
            // 太長的不必下載。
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
        // 個人偏好與音域只在獨唱時套用。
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
        // 線上房間可能預設接力，所以兩個人以上都要準備。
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
    /// 歌還要準備：先在待唱清單佔一個位置，並登記在 `waiting`。規則和直接點歌相同。
    /// 同一個人已經在等同一個工作時不會佔兩個。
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
        // 沒有登入的人分不出是不是同一位，各算一次。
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
        // 送出的同時可能剛好被請出房間。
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
        // 工作可能在登記前就已完成（例如曲庫已有同一首）。
        crate::events::try_enqueue(self, &job.id).await;
        Ok(())
    }
    /// 佔著位置的歌可以唱了。位置已經不在就算了。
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
    /// 歌還在歌曲庫主機：先下載，完成後再點。規則和直接點歌相同，先檢查一次才不會白下載。
    /// 完成後會回到 `enqueue`，所以這裡的型別要寫明。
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
        // 太長的歌略過；全部都太長才算錯誤。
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
        // 一次最多加入幾首由擁有者設定；還在處理的歌不算。
        if let Some(n) = party.list_limit(me.profile.as_ref()) {
            list.items.retain(|i| i.song.as_ref().is_some_and(|s| s.away || s.readiness.playable));
            list.items.truncate(n as usize);
        }
        // 還在歌曲庫主機的歌先下載，各自完成後加入。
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
        // 還在處理的歌略過，處理完可以再加一次。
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
            // 不能匯入的人存歌單時，略過點一次的歌：放進歌單就會留在曲庫。
            let keep = g
                .member(member)
                .and_then(|m| m.profile.as_ref())
                .is_some_and(|p| crate::api::imports::may_keep(self, p));
            let pick = |i: &QueueItem| {
                (keep || !i.song.temporary).then(|| (i.song.id.clone(), i.key as i32))
            };
            // 紀錄是新的在前，存成歌單時照演唱順序。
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
    /// 建立歌單並放入歌曲。一次性點歌的歌會因此保留到曲庫。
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

    /// 唱完：驗證 → 寫入資料庫 → 公布。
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
        // 帳號可能在唱的時候刪除：沒有人能管理的錄音不留。
        let unknown = self.unknown(recordings.iter().flat_map(|t| t.people.iter().cloned())).await;
        let (recordings, gone): (Vec<_>, Vec<_>) =
            recordings.into_iter().partition(|t| t.people.is_disjoint(&unknown));
        self.drop_takes(gone).await;
        // 這首要留，或擁有者選擇留下所有唱過的歌：先留進曲庫，成績才有歌曲可以掛。留不成就照一次性點歌處理。
        let mut once = item.song.temporary;
        if once && (item.keep || self.settings().party.keep_requests) {
            match crate::api::songs::keep(self, &item.song.id).await {
                Ok(()) => once = false,
                Err(e) => tracing::warn!("keep {}: {e}", item.song.id),
            }
        }
        if once {
            // 一次性點歌只顯示成績，不留紀錄。
            self.drop_takes(recordings).await;
            done = list;
        } else {
            // 不評分的演唱不留紀錄。要錄音的人例外：錄音要附在紀錄上，那筆紀錄沒有分數。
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
    /// 寫入成績並通知個人資料變更。
    /// `recording` 是錄音資料夾內的檔名，只來自這台主機的音訊引擎。
    pub async fn record(
        self: &Arc<Self>,
        p: Performance,
        recording: Option<(String, VoiceMeta)>,
    ) -> ApiResult<Performance> {
        let (perf, profile, badges) = self
            .db
            .write(move |c| {
                let mut p = p;
                // 沒有帳號的臨時訪客：成績留在歌曲上，不掛名。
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
            // 沒有房間的成績（單人練唱）只通知本人所在的房間。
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
            // 正在播放的引擎可能還沒有這首歌的旋律。
            r.poke.notify_one();
            // 歌詞可能改了，接力要跟著重新分配。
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
        // 還沒核對的新歌不屬於曲庫；待唱清單裡的已經由上一行更新。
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

    /// 定時器：流程推進、離線清理、每 2 秒存檔。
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
    /// 把唱歌時調整的個人效果寫進資料庫。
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
    /// 把房間裡調整的麥克風效果與音量寫進設定檔。呼叫者需持有 `settings_lock`。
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
            // 例如磁碟滿了：下次再存，不必等到清單又有變化。
            for r in ids.iter().filter_map(|i| self.rooms.by_id(i)) {
                r.lock().dirty = true;
            }
        }
    }
}

/// 點歌的人的習慣：導唱音量與補唱。
#[derive(Default)]
struct Taste {
    prefs: ItemPrefs,
    /** 主機開啟評分 */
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
