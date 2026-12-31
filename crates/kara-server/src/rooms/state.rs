//! Room rules. There is no I/O here: given an action and the current time, change the state and put
//! messages into each connection's queue.
mod together;
use super::outbox::{Outbox, encode};
use crate::util::{new_id, random_below};
use kara_core::*;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};

pub const MAX_QUEUE: usize = 500;
/// The device id of a phone microphone.
pub const PHONE: &str = "external";
const MAX_HISTORY: usize = 200;
/// Room state is broadcast on every change and carries only the most recent songs; get the full
/// history from `GET /rooms/{code}`.
const HISTORY_SENT: usize = 30;
const UNDO_STEPS: usize = 20;
/// For undo: the order before the operation, and the items this operation removed.
struct Undo {
    by: Id,
    at: f64,
    order: Vec<Id>,
    removed: Vec<QueueItem>,
    pinned: HashSet<Id>,
}
/// How many reactions each person may send per second at most, and how many in one burst.
const REACTIONS_PER_S: f64 = 8.0;
const REACTION_BURST: f64 = 12.0;
pub const MAX_MEMBERS: usize = 200;
/// At most this many of them may be guests, so members always have a place.
const MAX_GUESTS: usize = 160;
/// For this long after a command, old positions reported by the stage are not used.
const SETTLE_MS: f64 = 1500.0;
/// At least this long passes between starting playback and the first line. A song with a very short
/// intro waits a moment before making sound, so there is time to get ready.
const LEAD_MS: f64 = 4000.0;
/// How long online mode waits for others to submit their scores.
const GRACE_MS: f64 = 6000.0;
/// How long a song ended early waits for its score. It only takes this long when the engine does
/// not respond.
const CUT_MS: f64 = 10_000.0;
/// Once this long past the first line, a song ended early still counts as sung. When the first
/// line's position is unknown, count from the start.
const SUNG_MS: f64 = 2000.0;
const REMOVE_MEMBER_MS: f64 = 120_000.0;
const HOST_HANDOVER_MS: f64 = 15_000.0;
/// How long a removed person cannot rejoin.
const BLOCK_MS: f64 = 300_000.0;
const STAGE_LOST_MS: f64 = 60_000.0;
/// A timer stalled this long means the computer was asleep: on waking, that time must not count as
/// sung.
const SLEPT_MS: f64 = 20_000.0;
/// A difference this large between system time and actual elapsed time means the clock was
/// adjusted.
const CLOCK_STEP_MS: f64 = 2000.0;
/// The default delay of each leg in a chained relay when no latency is reported.
pub const DEFAULT_CHAIN_MS: f64 = 120.0;

const SUNG: &str = "the song has started, lines can be divided again before the next one";
/// Each person's part.
fn parts(l: &[SingerSlot]) -> Vec<Part> {
    let mut v: Vec<Part> = l.iter().map(|s| s.part).collect();
    v.sort();
    v
}
/// Keep assignments and recording consistent after singers, relay or lyrics change. `may_divide`
/// means singing has not started: once started, lines stay as they are.
/// In an online room everyone plays on their own device. With `Local`, only the host's plays the
/// backing track and nobody else can hear it, so it becomes singing together; `Together`,
/// conversely, is only used online.
fn mode_for(mode: RoomMode, is_local: bool) -> RoomMode {
    match (mode, is_local) {
        (RoomMode::Local, false) => RoomMode::Together,
        (RoomMode::Together, true) => RoomMode::Local,
        (m, _) => m,
    }
}
fn settle(i: &mut QueueItem, p: &ItemPrefs, mode: RoomMode, may_divide: bool, ctx: &Ctx) {
    if may_divide {
        divide(i, mode, ctx);
    }
    agree(i, p, ctx);
}
fn divide(i: &mut QueueItem, mode: RoomMode, ctx: &Ctx) {
    if i.singers.len() < 2 {
        i.relay = None;
    } else if i.relay.is_none() && mode == RoomMode::Split && i.song.parts < 2 {
        i.relay = Some(Relay::default());
    }
    if let Some(r) = &mut i.relay {
        // Each person needs their own part.
        let mut used: Vec<Part> = vec![];
        for s in &mut i.singers {
            if s.part == Part::All || used.contains(&s.part) {
                s.part = Part::EACH.into_iter().find(|p| !used.contains(p)).unwrap_or_default();
            }
            used.push(s.part);
        }
        let blank;
        let o = match ctx.notes.outlines.get(&i.song.id) {
            Some(o) => o,
            None => {
                blank = Outline::blank(r.plan.len());
                &blank
            }
        };
        let fits = r.plan.len() == o.len()
            && r.plan
                .chars()
                .all(|c| Part::from_letter(c).is_some_and(|p| p == Part::All || used.contains(&p)))
            && used.iter().all(|p| {
                r.order == RelayOrder::Custom
                    || r.plan.len() < used.len()
                    || r.plan.contains(p.letter())
            });
        if !fits {
            r.plan = if r.order == RelayOrder::Custom {
                o.mend(&r.plan, &used)
            } else {
                o.plan(r.order, &used, |n| random_below(n as u32) as usize)
            };
        }
    }
}
/// Who gets recorded. A relay is visible to all from the start, so everyone is recorded by default;
/// when singing together, only those who agreed. Someone who opted out stays unrecorded even after
/// being swapped out and back in.
fn agree(i: &mut QueueItem, p: &ItemPrefs, ctx: &Ctx) {
    let ids: Vec<Id> =
        i.singers.iter().filter_map(|s| s.profile.as_ref().map(|p| p.id.clone())).collect();
    let asked = |x: &Id| i.relay.is_some() || ctx.notes.agreed.contains(x);
    let may = |x: &Id| !p.refused.contains(x) && !ctx.notes.unknown.contains(x);
    let record = if p.record_set {
        i.record
    } else {
        ctx.recording && keeps(i, &ctx.party) && ids.iter().any(|x| may(x) && asked(x))
    };
    let out = ids
        .iter()
        .filter(|x| !(may(x) && (asked(x) || p.accepted.contains(*x))))
        .cloned()
        .collect();
    (i.record, i.unrecorded) = (record, out);
}

/// One-off songs keep no record, so there is nowhere to put a recording, unless they are to be kept
/// in the library.
fn keeps(i: &QueueItem, party: &PartySettings) -> bool {
    !i.song.temporary || i.keep || party.keep_requests
}

pub type Res<T> = Result<T, ApiError>;
fn err<T>(code: ErrorCode, m: &str) -> Res<T> {
    Err(ApiError::new(code, m))
}

/// Data the rules need that must first be read from the database or song package. Anything not
/// listed is either not needed or could not be read.
#[derive(Debug, Clone, Default)]
pub struct Notes {
    /** Looked up by song id, used to assign relays */
    pub outlines: HashMap<Id, Outline>,
    /** People with "Save recordings" on in their singing settings */
    pub agreed: HashSet<Id>,
    /**
     * People not in the database: temporary guests who are not signed in, or deleted accounts.
     * Nobody can manage their recordings, so they are not recorded
     */
    pub unknown: HashSet<Id>,
}
/// Settings and environment the rules need, passed in on every call, so settings changes take
/// effect immediately.
#[derive(Clone)]
pub struct Ctx {
    pub now: f64,
    pub party: PartySettings,
    pub native: bool,
    /** The host has scoring on */
    pub scoring: bool,
    /** The host has recording on */
    pub recording: bool,
    pub notes: Arc<Notes>,
    pub voices: Arc<Voices>,
    /** The local room's howl suppression setting */
    pub feedback_guard: Option<bool>,
    /** Everyone in the local room shares one microphone */
    pub shared_mic: bool,
}
/// Each person's own microphone effects (`SingerPrefs.fx`) and queue limit, shared by all rooms.
/// `dirty` is those not yet written to the database.
#[derive(Default)]
pub struct Voices(Mutex<(HashMap<Id, VoiceFx>, HashSet<Id>)>, Mutex<HashMap<Id, u32>>);
impl Voices {
    /// The queue limit the room owner set for this account; 0 means unlimited.
    pub fn limit(&self, id: &str) -> Option<u32> {
        self.1.lock().unwrap_or_else(|e| e.into_inner()).get(id).copied()
    }
    pub fn set_limits(&self, all: HashMap<Id, u32>) {
        *self.1.lock().unwrap_or_else(|e| e.into_inner()) = all;
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, (HashMap<Id, VoiceFx>, HashSet<Id>)> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn get(&self, id: &str) -> Option<VoiceFx> {
        self.lock().0.get(id).cloned()
    }
    /// A value that matches the database.
    pub fn set(&self, id: &str, fx: Option<VoiceFx>) {
        let mut g = self.lock();
        match fx {
            Some(f) => {
                g.0.insert(id.into(), f);
            }
            None => {
                g.0.remove(id);
            }
        }
    }
    /// A value adjusted while singing, saved later.
    fn edit(&self, id: &str, fx: VoiceFx) {
        let mut g = self.lock();
        g.0.insert(id.into(), fx);
        g.1.insert(id.into());
    }
    pub fn take_dirty(&self) -> Vec<(Id, VoiceFx)> {
        let mut g = self.lock();
        let d = std::mem::take(&mut g.1);
        d.into_iter().filter_map(|i| g.0.get(&i).cloned().map(|f| (i, f))).collect()
    }
}
/// A microphone currently using the singer's own effects; restored to `base` after the song.
struct Borrowed {
    by: Id,
    applied: VoiceFx,
    base: VoiceFx,
}

pub struct Conn {
    pub out: Arc<Outbox>,
    /// Incremented on each reconnect, so an old connection ending does not mark the new one offline
    /// by mistake.
    pub epoch: u64,
    /// Hash of the reconnect key chosen by the client.
    pub resume: Option<String>,
    pub role: Role,
    /// Connected with an API token: permissions never exceed a member's.
    api: bool,
    /// Source address when not signed in, used to count song requests.
    from: Option<String>,
    /// Remote control from another device; disconnected when the host turns phone remotes off.
    phone: bool,
    joined: u64,
    lost_at: Option<f64>,
    /// How many reactions can still be sent, and when this was last computed.
    reactions: (f64, f64),
}
/// Personal preferences, applied on song change.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ItemPrefs {
    pub guide: Option<f32>,
    pub fill_in: Option<bool>,
    /// Someone has decided about recording themselves, so changing singers later does not revert to
    /// the default.
    pub record_set: bool,
    /// People who opted out of recording for this song; being swapped out and back in does not
    /// change that.
    pub refused: HashSet<Id>,
    /// People who agreed to be recorded for this song, regardless of their personal settings.
    pub accepted: HashSet<Id>,
}
/// Guide vocal volume and vocal assist adjusted by hand on the stage. `was` is the personal setting
/// at the time; if the personal setting is changed later, it takes precedence.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Tuned {
    was: (Option<f32>, Option<bool>),
    now: (f32, bool),
}
/// How many singer adjustments are remembered at most.
const MAX_TUNED: usize = 200;
/// After removing a song still being prepared, it can be undone within this time; after that,
/// preparation stops.
const UNDO_PREPARING_MS: f64 = 60_000.0;
/// Who is singing this song; people who are not signed in are not told apart.
fn who(i: &QueueItem) -> String {
    i.singers
        .iter()
        .map(|s| s.profile.as_ref().or(i.requested_by.as_ref()).map_or("", |p| &p.id))
        .collect::<Vec<_>>()
        .join(",")
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Timer {
    Start,
    Next,
    Collect,
}

pub struct RoomInner {
    pub room: Room,
    pub is_local: bool,
    pub creator: Option<Id>,
    pub conns: HashMap<Id, Conn>,
    pub dirty: bool,
    pub empty_since: Option<f64>,
    pub prefs: HashMap<Id, ItemPrefs>,
    /// The last guide vocal volume and vocal assist adjusted by hand. With `StageTuning::Stage`,
    /// everyone uses this value.
    pub tuned: Option<(f32, bool)>,
    /// Values each person (or group) adjusted while singing. With `StageTuning::Person`, they apply
    /// only to their own songs.
    pub tuned_by: HashMap<String, Tuned>,
    /// Songs someone has positioned by hand (play next, drag). They stay in place when the queue
    /// order mode is switched.
    pub pinned: HashSet<Id>,
    /// The rule the current queue uses; not yet known right after startup.
    fair: Option<bool>,
    counter: u64,
    timer: Option<(Timer, f64)>,
    /// The user paused during the ready phase; wait for them to press play.
    hold: bool,
    command_at: f64,
    /// When the first line of the current song starts and the last one ends; known only after the
    /// engine loads the chart.
    sings_at: Option<(Id, f64, f64)>,
    finished: HashSet<Id>,
    pub results: Vec<Performance>,
    last: Option<QueueItem>,
    /// The take ids of the current and previous songs. Singing again is a new take, so recordings
    /// do not pile onto each other.
    takes: HashMap<Id, Id>,
    last_broadcast: f64,
    borrowed: HashMap<String, Borrowed>,
    /// A microphone's own effects or volume changed and are not yet written to the settings file.
    pub mics_dirty: bool,
    pub history: Vec<HistoryItem>,
    undo: Vec<Undo>,
    /// The current song was sung to its last word, not cut off before.
    sung: bool,
    /// Ended early, waiting for the engine to hand over scores and recordings.
    cut: bool,
    /// Ended early, but only after the last word.
    whole: bool,
    /// The engine failed to load it, so there will be no score.
    broken: bool,
    /// A song for which play now was pressed: it starts once the previous song's score has been
    /// viewed, without a countdown.
    rush: Option<Id>,
    /// Removed people: profile id or reconnect key hash, and expiry time.
    blocked: Vec<(String, f64)>,
    /// Songs requested by people who are not signed in: member id and source address.
    origins: HashMap<Id, (Id, String)>,
    /// Import jobs that failed to prepare. Their places are kept but do not use up the requester's
    /// quota.
    stuck: HashSet<Id>,
    /// Replaced room codes. People who were already inside can still reconnect with an old code
    /// after dropping.
    pub old_codes: Vec<String>,
    /// Each person's phone microphone settings (speaker, mute), reused when the phone reconnects.
    phones: HashMap<Id, (bool, bool)>,
    /// The connection sequence number when the main screen went offline: stages that join later can
    /// take over at once, while ones already there have to wait a while.
    main_left: u64,
    /// When the main screen reconnected. Its audio may never have stopped, so the first position it
    /// reports takes precedence.
    main_back: Option<f64>,
    /// `Together`: the totals so far for this song, not yet including this performance.
    pub before: Vec<Standing>,
    /// `Together`: the list whose recording consent has already been looked up: item id and each
    /// person.
    asked: Option<(Id, Vec<Id>)>,
    /// `Together`: people who have seen the score and returned to the waiting room.
    back: HashSet<Id>,
}
/// A clock anomaly between two timer ticks: how much the system time ran ahead or behind, and
/// whether the computer slept.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gap {
    pub shift: f64,
    pub slept: bool,
}
/// `wall` is the difference in system time and `real` in the monotonic clock; on some platforms the
/// monotonic clock stops during sleep, so both are checked.
pub fn clock_gap(wall: f64, real: f64) -> Option<Gap> {
    if wall.max(real) > SLEPT_MS {
        return Some(Gap { shift: wall, slept: true });
    }
    ((wall - real).abs() > CLOCK_STEP_MS).then_some(Gap { shift: wall - real, slept: false })
}
/// Things that must be done outside the lock.
#[derive(Debug, PartialEq)]
pub enum Effect {
    /// A song has ended. It counts as a play if it was sung to its last word.
    Played { song: Id, whole: bool },
    /** The list of people singing together changed; look up who consents to recording */
    Cast,
}

pub struct Join {
    pub kind: ClientKind,
    pub profile: Option<Profile>,
    pub role: Role,
    pub api: bool,
    pub from: Option<String>,
    /** Remote control from another device */
    pub phone: bool,
    pub resume: Option<String>,
    pub out: Arc<Outbox>,
}

fn clean(frames: &mut Vec<PitchFrame>) {
    frames.truncate(100);
    frames.retain(|f| {
        f.t_ms.is_finite()
            && f.confidence.is_finite()
            && f.rms_db.is_finite()
            && f.midi.is_none_or(|m| (0.0..=127.0).contains(&m))
    });
}
fn need_performer(kind: ClientKind) -> Res<()> {
    if matches!(kind, ClientKind::Stage | ClientKind::Singer) {
        Ok(())
    } else {
        err(ErrorCode::Forbidden, "only performers send pitch")
    }
}

impl RoomInner {
    pub fn new(
        id: Id,
        code: String,
        name: String,
        mode: RoomMode,
        is_local: bool,
        creator: Option<Id>,
        mics: Vec<MicConfig>,
    ) -> Self {
        let mode = mode_for(mode, is_local);
        Self {
            room: Room {
                party: Default::default(),
                feedback: Default::default(),
                shared_mic: false,
                starts_at: None,
                round: 1,
                tonight: vec![],
                is_local,
                id,
                code,
                name,
                mode,
                phase: RoomPhase::Idle,
                host: None,
                members: vec![],
                queue: vec![],
                current: None,
                history: vec![],
                queue_locked: false,
                can_undo: false,
                transport: Transport::default(),
                mics,
                phone_mics: vec![],
                revision: 1.0,
            },
            is_local,
            creator,
            conns: HashMap::new(),
            dirty: true,
            empty_since: Some(0.0),
            prefs: HashMap::new(),
            tuned: None,
            tuned_by: HashMap::new(),
            counter: 0,
            timer: None,
            hold: false,
            command_at: 0.0,
            finished: HashSet::new(),
            results: vec![],
            last: None,
            takes: HashMap::new(),
            last_broadcast: 0.0,
            sings_at: None,
            borrowed: HashMap::new(),
            mics_dirty: false,
            history: vec![],
            undo: vec![],
            sung: false,
            cut: false,
            whole: false,
            broken: false,
            rush: None,
            blocked: vec![],
            origins: HashMap::new(),
            stuck: HashSet::new(),
            old_codes: vec![],
            phones: HashMap::new(),
            main_left: 0,
            main_back: None,
            pinned: HashSet::new(),
            fair: None,
            before: vec![],
            asked: None,
            back: HashSet::new(),
        }
    }

    // ---- Sending messages ----
    /// Party rules and howl suppression are updated along with the settings, so the screen knows
    /// which operations are available.
    pub fn sync_settings(&mut self, ctx: &Ctx) {
        let guard = if self.is_local { ctx.feedback_guard } else { self.room.feedback.setting };
        let shared = self.is_local && ctx.shared_mic;
        if self.is_local && self.room.name != ctx.party.host_name {
            self.room.name = ctx.party.host_name.clone();
            self.changed();
        }
        if self.room.party == ctx.party
            && self.room.feedback.setting == guard
            && self.room.shared_mic == shared
        {
            return;
        }
        let countdown =
            std::mem::replace(&mut self.room.party, ctx.party.clone()).start_countdown_s;
        if countdown != ctx.party.start_countdown_s
            && self.room.phase == RoomPhase::Ready
            && !self.hold
        {
            self.timer = None;
            self.arm_start(ctx.now);
        }
        self.set_guard(guard);
        if self.fair.replace(ctx.party.fair_queue).is_some_and(|f| f != ctx.party.fair_queue) {
            self.rearrange(ctx.party.fair_queue);
        }
        if std::mem::replace(&mut self.room.shared_mic, shared) != shared
            && let Some(mut c) = self.room.current.take()
        {
            c.singers.iter_mut().for_each(|s| s.mic_id = None);
            self.assign_mics(&mut c);
            self.room.current = Some(c);
        }
        self.changed();
    }
    fn set_guard(&mut self, on: Option<bool>) {
        self.room.feedback.setting = on;
        if on == Some(false) {
            self.room.feedback.active.clear();
        }
    }
    /// The engine started or stopped suppressing howling on a microphone.
    pub fn feedback(&mut self, mic: &str, active: bool) {
        let a = &mut self.room.feedback.active;
        if a.iter().any(|m| m == mic) == active
            || (active && !self.room.mics.iter().any(|m| m.id == mic))
        {
            return;
        }
        if active {
            a.push(mic.into());
        } else {
            a.retain(|m| m != mic);
        }
        self.changed();
    }
    pub fn changed(&mut self) {
        // When a microphone is removed, its howl suppression indicator goes away too.
        let r = &mut self.room;
        r.feedback.active.retain(|a| r.mics.iter().any(|m| &m.id == a));
        self.room.revision += 1.0;
        self.dirty = true;
        let m = encode(&ServerMessage::RoomState { room: self.room.clone() });
        for c in self.live() {
            c.out.room(m.clone());
        }
    }
    fn live(&self) -> impl Iterator<Item = &Conn> {
        self.conns.values().filter(|c| c.lost_at.is_none())
    }
    fn transport_changed(&mut self, except: Option<&str>) {
        // A stage reporting its position (except has a value) does not need saving
        if except.is_none() {
            self.dirty = true;
        }
        let m = encode(&ServerMessage::Transport { transport: self.room.transport.clone() });
        for (id, c) in &self.conns {
            if c.lost_at.is_none() && Some(id.as_str()) != except {
                c.out.transport(m.clone());
            }
        }
    }
    pub fn broadcast(&self, m: &ServerMessage, lossy: bool, except: Option<&str>) {
        let m = encode(m);
        for (id, c) in &self.conns {
            if c.lost_at.is_some() || Some(id.as_str()) == except {
                continue;
            }
            if lossy { c.out.lossy(m.clone()) } else { c.out.control(m.clone()) }
        }
    }
    pub fn broadcast_job(&self, j: &ImportJob, lossy: bool) {
        let all = encode(&ServerMessage::Job { job: j.clone() });
        let rest = encode(&ServerMessage::Job { job: ImportJob { review: None, ..j.clone() } });
        for (id, c) in self.conns.iter().filter(|(_, c)| c.lost_at.is_none()) {
            let m =
                if crate::api::reviews::sees(self.member(id).and_then(|m| m.profile.as_ref()), j) {
                    all.clone()
                } else {
                    rest.clone()
                };
            if lossy { c.out.lossy(m) } else { c.out.control(m) }
        }
    }
    pub fn send_to(&self, member: &str, m: &ServerMessage) -> bool {
        match self.conns.get(member) {
            Some(c) if c.lost_at.is_none() => {
                c.out.control(encode(m));
                true
            }
            _ => false,
        }
    }

    // ---- Members ----
    pub fn member(&self, id: &str) -> Option<&Member> {
        self.room.members.iter().find(|m| m.id == id)
    }
    fn member_mut(&mut self, id: &str) -> Option<&mut Member> {
        self.room.members.iter_mut().find(|m| m.id == id)
    }
    pub fn connected(&self) -> usize {
        self.live().count()
    }

    /// Join or reconnect. Returns (member id, connection sequence number).
    pub fn join(&mut self, j: Join, now: f64) -> Res<(Id, u64)> {
        self.blocked.retain(|b| b.1 > now);
        let keys = [j.resume.as_ref(), j.profile.as_ref().map(|p| &p.id)];
        if j.role != Role::Owner && self.blocked.iter().any(|b| keys.contains(&Some(&b.0))) {
            return err(ErrorCode::RemovedFromRoom, "removed from this room");
        }
        self.counter += 1;
        let epoch = self.counter;
        let by_key = j.resume.as_ref().and_then(|k| {
            self.conns.iter().find(|(_, c)| c.resume.as_ref() == Some(k)).map(|(id, _)| id.clone())
        });
        // The same reconnect key switched accounts or signed out: treat it as another person,
        // without carrying over the old identity, host role or microphone.
        let by_key = by_key.filter(|id| {
            let old = self
                .member(id)
                .and_then(|m| m.profile.as_ref())
                .map(|p| p.id.clone())
                .filter(|p| !p.starts_with("guest-"));
            let same = old.is_none() || old.as_ref() == j.profile.as_ref().map(|p| &p.id);
            if !same {
                if let Some(c) = self.conns.get(id) {
                    c.out.close();
                }
                self.remove_member(id);
            }
            same
        });
        // Without a reconnect key, an offline member with the same account and client kind is
        // treated as the same person.
        let found = by_key.or_else(|| {
            let pid = j.profile.as_ref().map(|p| &p.id)?;
            self.room
                .members
                .iter()
                .find(|m| {
                    !m.connected
                        && m.kind == j.kind
                        && m.profile.as_ref().is_some_and(|p| &p.id == pid)
                })
                .map(|m| m.id.clone())
        });
        let id = match found {
            Some(id) => {
                if let Some(m) = self.member_mut(&id) {
                    m.connected = true;
                    m.kind = j.kind;
                    m.profile = j.profile;
                    (m.ready, m.loaded) = (false, None);
                }
                let joined = self.conns.get(&id).map_or(epoch, |c| {
                    c.out.close();
                    c.joined
                });
                if self.is_local
                    && self.room.host.as_ref() == Some(&id)
                    && let Some(lost) = self.conns.get(&id).and_then(|c| c.lost_at)
                {
                    // If someone seeked or paused while it was away, the command wins and the old
                    // position reported on return is not used.
                    if self.command_at > lost {
                        self.command_at = now;
                    } else {
                        self.main_back = Some(now);
                    }
                }
                self.conns.insert(
                    id.clone(),
                    Conn {
                        out: j.out,
                        epoch,
                        resume: j.resume,
                        role: j.role,
                        api: j.api,
                        from: j.from,
                        phone: j.phone,
                        joined,
                        lost_at: None,
                        reactions: (REACTION_BURST, now),
                    },
                );
                id
            }
            None => {
                self.make_room(j.kind, j.role)?;
                let id = new_id();
                let order = self
                    .room
                    .members
                    .iter()
                    .map(|m| m.order as u32 + 1)
                    .max()
                    .unwrap_or(0)
                    .min(255) as u8;
                self.room.members.push(Member {
                    id: id.clone(),
                    kind: j.kind,
                    profile: j.profile,
                    mic: j.kind == ClientKind::Singer,
                    latency_ms: None,
                    connected: true,
                    order,
                    ready: false,
                    watching: false,
                    loaded: None,
                    key: None,
                });
                self.conns.insert(
                    id.clone(),
                    Conn {
                        out: j.out,
                        epoch,
                        resume: j.resume,
                        role: j.role,
                        api: j.api,
                        from: j.from,
                        phone: j.phone,
                        joined: epoch,
                        lost_at: None,
                        reactions: (REACTION_BURST, now),
                    },
                );
                id
            }
        };
        self.empty_since = None;
        self.elect_host(now);
        self.arm_start(now);
        self.changed();
        Ok((id, epoch))
    }
    /// Stages and the owner can always get in; members are not crowded out by guests. When full,
    /// first free the places of guests who are already offline.
    fn make_room(&mut self, kind: ClientKind, role: Role) -> Res<()> {
        if kind == ClientKind::Stage || role == Role::Owner {
            return Ok(());
        }
        let full = |s: &Self| {
            s.room.members.len() >= MAX_MEMBERS
                || (role == Role::Guest
                    && s.conns.values().filter(|c| c.role == Role::Guest).count() >= MAX_GUESTS)
        };
        if !full(self) {
            return Ok(());
        }
        let gone = self
            .conns
            .iter()
            .filter(|(_, c)| c.role == Role::Guest)
            .filter_map(|(i, c)| Some((c.lost_at?, i.clone())))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, id)) = gone {
            self.remove_member(&id);
        }
        if full(self) { err(ErrorCode::RoomFull, "room is full") } else { Ok(()) }
    }
    pub fn leave(&mut self, id: &str, epoch: u64, now: f64) {
        let Some(c) = self.conns.get_mut(id).filter(|c| c.epoch == epoch && c.lost_at.is_none())
        else {
            return;
        };
        c.lost_at = Some(now);
        if self.is_authority(id) {
            // While the stage reloads its page, the song stays where it was and waits for it to
            // return.
            let p = self.position(now);
            self.anchor(p, now);
        }
        if self.room.host.as_deref() == Some(id) {
            self.main_left = self.counter;
        }
        if let Some(m) = self.member_mut(id) {
            m.connected = false;
            (m.ready, m.loaded) = (false, None);
        }
        self.elect_host(now);
        if self.connected() == 0 {
            self.empty_since = Some(now);
        }
        self.changed();
    }
    fn remove_member(&mut self, id: &str) {
        self.detach_phone(id);
        self.phones.remove(id);
        self.conns.remove(id);
        self.room.members.retain(|m| m.id != id);
        self.normalize_order();
    }
    /// The host of the local room is the stage that plays the audio; the host of an online room is
    /// the person running it.
    fn elect_host(&mut self, now: f64) {
        let ok = |s: &Self, id: &str| {
            s.conns.get(id).is_some_and(|c| c.lost_at.is_none_or(|t| now - t < HOST_HANDOVER_MS))
        };
        // While the main screen reloads, wait for it so the audio does not jump to another screen.
        // A stage opened at this time is the exception: it is most likely the same one reopened in
        // another tab.
        if self.is_local
            && let Some(h) = &self.room.host
            && self.conns.get(h).is_some_and(|c| c.lost_at.is_some())
        {
            let new = self
                .conns
                .iter()
                .filter(|(i, c)| {
                    c.lost_at.is_none()
                        && c.joined > self.main_left
                        && self.member(i).is_some_and(|m| m.kind == ClientKind::Stage)
                })
                .max_by_key(|(_, c)| c.joined)
                .map(|(i, _)| i.clone());
            if new.is_some() {
                self.room.host = new;
                return;
            }
        }
        if let Some(h) = &self.room.host
            && ok(self, h)
            && (!self.is_local || self.member(h).is_some_and(|m| m.kind == ClientKind::Stage))
        {
            // When the room owner connects, give the host role back to them.
            let creator_here = |s: &Self| {
                s.room
                    .members
                    .iter()
                    .find(|m| {
                        m.connected
                            && s.creator.is_some()
                            && m.profile.as_ref().map(|p| &p.id) == s.creator.as_ref()
                    })
                    .map(|m| m.id.clone())
            };
            let host_is_creator = self.member(h).and_then(|m| m.profile.as_ref()).map(|p| &p.id)
                == self.creator.as_ref();
            if !self.is_local
                && !host_is_creator
                && let Some(c) = creator_here(self)
            {
                self.room.host = Some(c);
            }
            return;
        }
        let rank = |m: &Member| {
            let creator = self.creator.is_some()
                && m.profile.as_ref().map(|p| &p.id) == self.creator.as_ref();
            let guest = m.profile.as_ref().is_none_or(|p| p.role == Role::Guest);
            (
                !creator,
                guest,
                m.kind == ClientKind::Viewer,
                self.conns.get(&m.id).map_or(u64::MAX, |c| c.joined),
            )
        };
        self.room.host = self
            .room
            .members
            .iter()
            .filter(|m| m.connected && (!self.is_local || m.kind == ClientKind::Stage))
            .min_by_key(|m| rank(m))
            .map(|m| m.id.clone());
    }
    fn normalize_order(&mut self) {
        let mut v: Vec<(u8, usize)> =
            self.room.members.iter().enumerate().map(|(i, m)| (m.order, i)).collect();
        v.sort();
        for (n, (_, i)) in v.into_iter().enumerate() {
            self.room.members[i].order = n.min(255) as u8;
        }
    }
    /// How late each person's backing track is in Chain mode: the sum of the delays of all earlier
    /// legs.
    pub fn chain(&self) -> Vec<(Id, u8, f64)> {
        let mut v: Vec<&Member> = self
            .room
            .members
            .iter()
            .filter(|m| m.connected && m.kind == ClientKind::Singer)
            .collect();
        v.sort_by_key(|m| m.order);
        let mut delay = 0.0;
        v.into_iter()
            .enumerate()
            .map(|(i, m)| {
                if i > 0 {
                    delay += m.latency_ms.map_or(DEFAULT_CHAIN_MS, |x| x as f64);
                }
                (m.id.clone(), i as u8, delay)
            })
            .collect()
    }

    // ---- Permissions ----
    fn role(&self, id: &str) -> Role {
        self.conns.get(id).map_or(Role::Guest, |c| c.role)
    }
    /// Members and above, the stage, and the host of an online room.
    pub fn can_manage(&self, id: &str) -> bool {
        self.role(id) != Role::Guest
            || self.member(id).is_some_and(|m| m.kind == ClientKind::Stage)
            || (!self.is_local && self.room.host.as_deref() == Some(id))
    }
    fn need_admin(&self, id: &str) -> Res<()> {
        if self.can_admin(id) {
            Ok(())
        } else {
            err(ErrorCode::Forbidden, "only the host can change this")
        }
    }
    fn can_admin(&self, id: &str) -> bool {
        if self.is_local {
            return self.can_manage(id);
        }
        self.role(id) == Role::Owner || self.room.host.as_deref() == Some(id)
    }
    fn involved(&self, id: &str, item: &QueueItem) -> bool {
        let pid = self.member(id).and_then(|m| m.profile.as_ref()).map(|p| p.id.as_str());
        item.singers.iter().any(|s| {
            s.member_id.as_deref() == Some(id)
                || (pid.is_some() && s.profile.as_ref().map(|p| p.id.as_str()) == pid)
        }) || (pid.is_some() && item.requested_by.as_ref().map(|p| p.id.as_str()) == pid)
    }
    fn need_manage(&self, id: &str) -> Res<()> {
        if self.can_manage(id) {
            Ok(())
        } else {
            err(ErrorCode::Forbidden, "only members can do this")
        }
    }
    /// People not bound by party rules: the room owner, a screen on the host with no sign-in, and
    /// the host of an online room.
    /// Members can also open a stage on their own device, so a signed-in member's stage follows the
    /// member's permissions.
    fn is_host(&self, id: &str) -> bool {
        self.role(id) == Role::Owner
            || (self.role(id) == Role::Guest
                && self.member(id).is_some_and(|m| m.kind == ClientKind::Stage))
            || (!self.is_local && self.room.host.as_deref() == Some(id))
    }
    fn allowed(&self, id: &str, level: PartyLevel) -> bool {
        self.is_host(id)
            || match level {
                PartyLevel::Owner => false,
                PartyLevel::Members => self.can_manage(id),
                PartyLevel::Everyone => true,
            }
    }
    fn need(&self, id: &str, level: PartyLevel, what: &str) -> Res<()> {
        if self.allowed(id, level) { Ok(()) } else { err(ErrorCode::Forbidden, what) }
    }
    /// Other people's songs follow the party rules; songs you requested or are singing are always
    /// allowed.
    fn need_item(&self, id: &str, item: &QueueItem, level: PartyLevel) -> Res<()> {
        if self.involved(id, item) { Ok(()) } else { self.need(id, level, "not your item") }
    }
    /// Changing how the song being sung sounds.
    fn need_control(&self, id: &str, ctx: &Ctx) -> Res<()> {
        if self.room.current.as_ref().is_some_and(|i| self.involved(id, i)) {
            Ok(())
        } else {
            self.need(id, ctx.party.can_control, "you cannot change someone else's song")
        }
    }
    fn pause(&mut self, now: f64) {
        match self.room.phase {
            RoomPhase::Ready => {
                self.hold = true;
                self.timer = None;
            }
            RoomPhase::Singing => {
                let p = self.position(now);
                self.anchor(p, now);
                self.room.transport.playing = false;
                self.command_at = now;
                self.stop_collecting();
                self.transport_changed(None);
            }
            _ => {}
        }
    }
    /// Someone not in this room asks it to pause, for example after entering an online room while
    /// the host is still playing. The rules are the same as inside the room; `here` means a screen
    /// on the host.
    pub fn pause_from_away(&mut self, who: Option<&Profile>, here: bool, ctx: &Ctx) -> Res<()> {
        let mine = who.is_some_and(|p| {
            self.room.current.as_ref().is_some_and(|c| {
                c.requested_by.as_ref().is_some_and(|r| r.id == p.id)
                    || c.singers.iter().any(|s| s.profile.as_ref().is_some_and(|x| x.id == p.id))
            })
        });
        let ok = here
            || mine
            || match ctx.party.can_control {
                PartyLevel::Owner => who.is_some_and(|p| p.role == Role::Owner),
                PartyLevel::Members => who.is_some_and(|p| p.role != Role::Guest),
                PartyLevel::Everyone => who.is_some(),
            };
        if !ok {
            return err(ErrorCode::Forbidden, "you cannot change someone else's song");
        }
        self.pause(ctx.now);
        Ok(())
    }
    /// Actions that interrupt the person singing.
    fn need_disrupt(&self, id: &str, ctx: &Ctx) -> Res<()> {
        if self.room.current.as_ref().is_some_and(|i| self.involved(id, i)) {
            Ok(())
        } else {
            self.need(id, ctx.party.can_skip, "you cannot skip or seek")
        }
    }

    // ---- Clock ----
    pub fn position(&self, now: f64) -> f64 {
        self.room.transport.position_at(now)
    }
    fn anchor(&mut self, position: f64, now: f64) {
        let max = self.room.current.as_ref().map_or(0.0, |c| c.song.duration_ms as f64) + 30_000.0;
        self.room.transport.position_ms =
            position.clamp(-LEAD_MS * self.room.transport.rate as f64, max);
        self.room.transport.at = now;
    }
    /// The engine has loaded the chart. A song with neither lyrics nor notes does not need to wait.
    pub fn set_sings_at(&mut self, item: &str, chart: Option<&Chart>) {
        let first = chart.and_then(|c| {
            c.lines
                .iter()
                .map(|l| l.start_ms)
                .min()
                .or_else(|| c.notes.iter().map(|n| n.start_ms).min())
                .map(|t| t as f64 + c.offset_ms as f64)
        });
        // Choirs often go on after the singer is done.
        let last = chart.and_then(|c| {
            c.lines
                .iter()
                .filter(|l| !l.background)
                .map(|l| l.end_ms)
                .max()
                .or_else(|| c.notes.iter().map(|n| n.end_ms).max())
                .map(|t| t as f64 + c.offset_ms as f64)
        });
        self.sings_at = first.map(|t| (item.into(), t, last.unwrap_or(f64::INFINITY)));
    }
    /// How long to wait when starting from the beginning, in song milliseconds. The position is
    /// negative during this time, lyrics and pitch advance as usual, and sound starts at 0.
    fn lead(&self) -> f64 {
        let first = self.sings_at.as_ref().filter(|x| self.is_current(&x.0)).map(|x| x.1);
        first.map_or(0.0, |t| (LEAD_MS * self.room.transport.rate as f64 - t.max(0.0)).max(0.0))
    }
    /// Who plays the audio: in local mode, the host stage; in online mode, each plays its own,
    /// following the server clock.
    fn authority(&self) -> Option<&str> {
        if self.room.mode != RoomMode::Local {
            return None;
        }
        let h = self.room.host.as_deref()?;
        self.member(h).filter(|m| m.connected && m.kind == ClientKind::Stage).map(|_| h)
    }
    fn is_authority(&self, id: &str) -> bool {
        self.authority() == Some(id)
    }
    fn performer_ready(&self, ctx: &Ctx) -> bool {
        (self.is_local && ctx.native)
            || self
                .room
                .members
                .iter()
                .any(|m| m.connected && matches!(m.kind, ClientKind::Stage | ClientKind::Singer))
    }

    // ---- Flow Idle → Ready → Singing → Result → next song ----
    fn arm_start(&mut self, now: f64) {
        // Singing together waits for everyone to press ready; see `together`.
        if self.together() {
            return;
        }
        let s = self.room.party.start_countdown_s;
        if s > 0 && self.room.phase == RoomPhase::Ready && !self.hold && self.timer.is_none() {
            self.timer = Some((Timer::Start, now + s as f64 * 1000.0));
        }
    }
    /// Move to the next song. Return to Idle when there are none.
    fn advance(&mut self, ctx: &Ctx, force: bool) {
        if let Some(c) = &self.room.current {
            // Scores of one-off requests are not saved, so there is no id to look up.
            let performances = if c.song.temporary {
                vec![]
            } else {
                self.results.iter().map(|p| p.id.clone()).collect()
            };
            self.history.insert(
                0,
                HistoryItem {
                    item: c.clone(),
                    skipped: !self.sung,
                    finished_at: ctx.now,
                    performances,
                },
            );
            self.history.truncate(MAX_HISTORY);
            self.show_history();
        }
        self.sung = false;
        self.last = self.room.current.take().or(self.last.take());
        self.results.clear();
        self.finished.clear();
        self.timer = None;
        self.hold = false;
        (self.cut, self.broken) = (false, false);
        let rush = self.rush.take();
        let t = &mut self.room.transport;
        *t = Transport {
            playing: false,
            position_ms: 0.0,
            at: ctx.now,
            rate: 1.0,
            key: 0,
            mix: t.mix.clone(),
            loop_ms: None,
            fill_in: t.fill_in,
            guide_voice: None,
        };
        self.command_at = ctx.now;
        self.room.phase = RoomPhase::Idle;
        self.prune_prefs();
        self.new_round();
        let rush = rush.is_some_and(|i| self.room.queue.first().is_some_and(|q| q.id == i));
        if !(self.flows(ctx) || force || rush) {
            return;
        }
        // Songs still being prepared stay where they are; sing the ones behind them first.
        let Some(at) = self.room.queue.iter().position(|i| i.job_id.is_none()) else { return };
        let mut item = self.room.queue.remove(at);
        item.scoring &= ctx.scoring;
        for u in &mut self.undo {
            u.order.retain(|x| *x != item.id);
        }
        // Guide vocal volume and vocal assist: when the whole stage shares them, keep the last
        // adjusted values; otherwise use this person's own, not the previous singer's.
        let d = &ctx.party.singer_defaults;
        let mut v = (d.guide_level, d.fill_in);
        match ctx.party.stage_tuning {
            StageTuning::Stage => {
                if let Some(t) = self.tuned {
                    v = t;
                }
            }
            StageTuning::Person => {
                let own = self.wishes(&item.id);
                v = (own.0.unwrap_or(v.0), own.1.unwrap_or(v.1));
                if let Some(x) = self.tuned_by.get(&who(&item)).filter(|x| x.was == own) {
                    v = x.now;
                }
            }
        }
        (self.room.transport.mix.lead, self.room.transport.fill_in) = v;
        self.make_current(item);
        if rush {
            self.start(ctx.now);
        } else {
            self.arm_start(ctx.now);
        }
    }
    fn make_current(&mut self, mut item: QueueItem) {
        if self.together() {
            self.open_round(&mut item);
        } else {
            self.assign_mics(&mut item);
        }
        let t = &mut self.room.transport;
        (t.key, t.rate) = (item.key, item.rate);
        self.room.current = Some(item);
        self.room.phase = RoomPhase::Ready;
    }
    /// The requester's guide vocal volume and vocal assist from their personal settings.
    fn wishes(&self, item: &str) -> (Option<f32>, Option<bool>) {
        self.prefs.get(item).map_or((None, None), |p| (p.guide, p.fill_in))
    }
    /// Someone adjusted the guide vocal volume or vocal assist by hand: apply it the next time the
    /// same people are up, or to the next song when the whole stage shares it.
    fn keep_tuning(&mut self, how: StageTuning) {
        let now = (self.room.transport.mix.lead, self.room.transport.fill_in);
        match (how, &self.room.current) {
            (StageTuning::Stage, _) => self.tuned = Some(now),
            (StageTuning::Person, Some(c)) => {
                let (k, was) = (who(c), self.wishes(&c.id));
                if self.tuned_by.len() >= MAX_TUNED && !self.tuned_by.contains_key(&k) {
                    self.tuned_by.clear();
                }
                self.tuned_by.insert(k, Tuned { was, now });
            }
            (StageTuning::Person, None) => {}
        }
        self.dirty = true;
    }
    /// Server restart: the current song starts from the beginning and waits for someone to press
    /// play.
    pub fn restore(
        &mut self,
        queue: Vec<QueueItem>,
        current: Option<QueueItem>,
        history: Vec<HistoryItem>,
        locked: bool,
    ) {
        self.room.queue = queue;
        self.room.queue_locked = locked;
        self.history = history;
        self.show_history();
        if let Some(c) = current {
            self.make_current(c);
            self.hold = true;
        }
    }
    fn show_history(&mut self) {
        self.room.history = self.history.iter().take(HISTORY_SENT).cloned().collect();
    }
    /// When this song was last in this room; now, if it is still in the queue or can be restored by
    /// undo.
    pub fn last_seen(&self, song: &str, now: f64) -> Option<f64> {
        let busy = self
            .room
            .queue
            .iter()
            .chain(&self.room.current)
            .chain(self.undo.iter().flat_map(|u| &u.removed))
            .any(|i| i.song.id == song);
        if busy {
            return Some(now);
        }
        self.history
            .iter()
            .filter(|h| h.item.song.id == song)
            .map(|h| h.finished_at)
            .reduce(f64::max)
    }
    pub fn sings(&self, song: &str) -> bool {
        self.room.current.as_ref().is_some_and(|i| i.song.id == song)
    }
    /// This person requested the song, and it is being sung or is in the queue.
    pub fn requested(&self, song: &str, who: &str) -> bool {
        self.room
            .queue
            .iter()
            .chain(&self.room.current)
            .any(|i| i.song.id == song && i.requested_by.as_ref().is_some_and(|p| p.id == who))
    }
    /// Being played, or in the queue.
    pub fn uses(&self, song: &str) -> bool {
        self.room.queue.iter().chain(&self.room.current).any(|i| i.song.id == song)
    }
    /// Room state including the full performance history.
    pub fn full(&self) -> Room {
        Room { history: self.history.clone(), ..self.room.clone() }
    }
    /// Singers with no assigned microphone: first use the one bound to them, then hand out free
    /// ones in order. With a single shared one, everyone uses it.
    fn assign_mics(&self, item: &mut QueueItem) {
        let mut used: HashSet<String> =
            item.singers.iter().filter_map(|s| s.mic_id.clone()).collect();
        let mics: Vec<&MicConfig> = self.room.mics.iter().filter(|m| m.enabled).collect();
        if self.room.shared_mic {
            let chosen = item
                .singers
                .iter()
                .find_map(|s| mics.iter().find(|m| s.mic_id.as_ref() == Some(&m.id)));
            let theirs = || {
                mics.iter().find(|m| {
                    m.profile_id.is_some()
                        && item
                            .singers
                            .iter()
                            .any(|s| s.profile.as_ref().map(|p| &p.id) == m.profile_id.as_ref())
                })
            };
            let one = chosen.or_else(theirs).or(mics.first()).map(|m| m.id.clone());
            item.singers.iter_mut().for_each(|s| s.mic_id = one.clone());
            return;
        }
        // When microphones are passed around, one fixed to a person must still be usable for songs
        // they are not singing; a phone belongs only to its owner.
        let here: HashSet<String> =
            item.singers.iter().filter_map(|s| s.profile.as_ref().map(|p| p.id.clone())).collect();
        let idle = |m: &MicConfig| {
            m.device_id != PHONE && m.profile_id.as_ref().is_none_or(|p| !here.contains(p))
        };
        for s in item.singers.iter_mut().filter(|s| s.mic_id.is_none()) {
            let pid = s.profile.as_ref().map(|p| p.id.as_str());
            let mine = mics
                .iter()
                .find(|m| pid.is_some() && m.profile_id.as_deref() == pid && !used.contains(&m.id));
            let free = || {
                mics.iter()
                    .find(|m| m.profile_id.is_none() && !used.contains(&m.id))
                    .or_else(|| mics.iter().find(|m| idle(m) && !used.contains(&m.id)))
            };
            if let Some(m) = mine.or_else(free) {
                used.insert(m.id.clone());
                s.mic_id = Some(m.id.clone());
            }
        }
        // In a relay without enough microphones they are passed around, and the lines show who is
        // who. Phones are given only to their owners.
        if item.relay.is_some() && item.singers.iter().any(|s| s.mic_id.is_none()) {
            let pass: Vec<&&MicConfig> = mics.iter().filter(|m| m.device_id != PHONE).collect();
            for (n, s) in item.singers.iter_mut().filter(|s| s.mic_id.is_none()).enumerate() {
                s.mic_id = (!pass.is_empty()).then(|| pass[n % pass.len()].id.clone());
            }
        }
    }
    fn start(&mut self, now: f64) {
        self.room.phase = RoomPhase::Singing;
        self.timer = None;
        self.hold = false;
        self.finished.clear();
        self.results.clear();
        self.sung = false;
        (self.cut, self.broken, self.rush) = (false, false, None);
        if let Some(c) = &self.room.current {
            let keep: Vec<&Id> = self.last.iter().map(|l| &l.id).collect();
            self.takes.retain(|k, _| keep.contains(&k));
            self.takes.insert(
                c.id.clone(),
                format!("{}-{}", c.id, crate::util::hex(&crate::util::random_bytes::<4>())),
            );
        }
        if self.room.transport.position_ms <= 0.0 {
            self.room.transport.position_ms = -self.lead();
        }
        self.room.transport.playing = true;
        self.room.transport.at = now;
        self.command_at = now;
        self.room.starts_at = None;
        self.tally();
    }
    /// End early: jump to the end of the song, after which, as with a finished song, the engine
    /// hands over scores and recordings up to that point.
    /// Returns false if singing has not started, nobody can submit a score, or it is pressed again
    /// while already waiting, and the next song starts right away.
    fn cut_short(&mut self, ctx: &Ctx) -> bool {
        let Some(c) = self
            .room
            .current
            .as_ref()
            .filter(|_| self.room.phase == RoomPhase::Singing && !self.cut && !self.broken)
        else {
            return false;
        };
        let (first, last) = self
            .sings_at
            .as_ref()
            .filter(|x| x.0 == c.id)
            .map_or((0.0, f64::INFINITY), |x| (x.1.max(0.0), x.2));
        let (now, end) = (ctx.now, c.song.duration_ms as f64);
        let singer = if self.room.mode == RoomMode::Local {
            self.authority().is_some() || (self.is_local && ctx.native)
        } else {
            !self.expected().is_empty()
        };
        let at = self.position(now);
        if !singer || at < first + SUNG_MS {
            return false;
        }
        self.whole = at >= last;
        self.anchor(end, now);
        let t = &mut self.room.transport;
        (t.playing, t.loop_ms) = (true, None);
        self.command_at = now;
        self.cut = true;
        self.timer = Some((Timer::Collect, now + CUT_MS));
        true
    }
    /// The performance has ended. With no score, move straight to the next song.
    fn finish(&mut self, ctx: &Ctx, fx: &mut Vec<Effect>) {
        let Some(cur) = &self.room.current else { return };
        self.sung = !self.cut || self.whole;
        fx.push(Effect::Played { song: cur.song.id.clone(), whole: self.sung });
        let p = self.position(ctx.now);
        self.anchor(p, ctx.now);
        self.room.transport.playing = false;
        // Unscored songs have no score screen.
        let none = self.results.iter().all(|p| p.score.is_none());
        if none || self.result_ms(ctx) == 0.0 {
            if !none {
                self.broadcast(
                    &ServerMessage::Result { performances: self.results.clone() },
                    false,
                    None,
                );
            }
            self.advance(ctx, false);
        } else {
            self.room.phase = RoomPhase::Result;
            self.tally();
            self.timer = (self.flows(ctx) || self.rush.is_some())
                .then_some((Timer::Next, ctx.now + self.result_ms(ctx)));
            self.broadcast(
                &ServerMessage::Result { performances: self.results.clone() },
                false,
                None,
            );
        }
        self.changed();
    }

    // ---- Song requests ----
    /// Fair rotation: each person's nth song goes after everyone's nth song and before the (n+1)th.
    fn fair_index(&self, who: &str) -> usize {
        let key = |i: &QueueItem| i.requested_by.as_ref().map(|p| p.id.clone()).unwrap_or_default();
        let mut count: HashMap<String, usize> = HashMap::new();
        if let Some(c) = self.room.current.as_ref().filter(|_| self.room.phase != RoomPhase::Result)
        {
            count.insert(key(c), 1);
        }
        let mut rounds = Vec::with_capacity(self.room.queue.len());
        for i in &self.room.queue {
            let n = count.entry(key(i)).or_default();
            rounds.push(*n);
            *n += 1;
        }
        let mine = count.get(who).copied().unwrap_or(0);
        rounds.iter().position(|r| *r > mine).unwrap_or(rounds.len())
    }
    /// Reorder waiting songs when switching between "take turns" and "request order".
    /// Hand-positioned songs keep their place number, and the rest fill the gaps by rule:
    /// when taking turns, pick each time the earliest song of whoever has had the fewest turns so
    /// far, which matches adding songs one by one with `fair_index`; otherwise order by request
    /// time.
    fn rearrange(&mut self, fair: bool) {
        let mut order: Vec<usize> = (0..self.room.queue.len())
            .filter(|i| !self.pinned.contains(&self.room.queue[*i].id))
            .collect();
        order.sort_by(|a, b| self.room.queue[*a].added_at.total_cmp(&self.room.queue[*b].added_at));
        let key = |i: &QueueItem| i.requested_by.as_ref().map(|p| p.id.clone()).unwrap_or_default();
        let mut turns: HashMap<Id, usize> = HashMap::new();
        if let Some(c) = self.room.current.as_ref().filter(|_| self.room.phase != RoomPhase::Result)
        {
            turns.insert(key(c), 1);
        }
        let mut to = Vec::with_capacity(self.room.queue.len());
        for (at, item) in self.room.queue.iter().enumerate() {
            let i = if self.pinned.contains(&item.id) {
                at
            } else {
                let n = if fair {
                    order
                        .iter()
                        .enumerate()
                        .min_by_key(|(n, i)| {
                            (turns.get(&key(&self.room.queue[**i])).copied().unwrap_or(0), *n)
                        })
                        .map_or(0, |x| x.0)
                } else {
                    0
                };
                order.remove(n)
            };
            *turns.entry(key(&self.room.queue[i])).or_default() += 1;
            to.push(i);
        }
        if to.iter().enumerate().all(|(a, b)| a == *b) {
            return;
        }
        self.remember("", vec![]);
        let mut old: Vec<Option<QueueItem>> =
            std::mem::take(&mut self.room.queue).into_iter().map(Some).collect();
        self.room.queue = to.into_iter().filter_map(|i| old[i].take()).collect();
    }
    /// `by` is the requesting member. They may have left by the time an import finishes, in which
    /// case `trusted` decides whether guest restrictions apply.
    pub fn enqueue(
        &mut self,
        by: Option<&str>,
        trusted: bool,
        item: QueueItem,
        prefs: ItemPrefs,
        next: bool,
        ctx: &Ctx,
    ) -> Res<()> {
        self.insert(by, trusted, item, prefs, next, ctx)?;
        if self.room.phase == RoomPhase::Idle && self.flows(ctx) {
            self.advance(ctx, false);
        }
        self.changed();
        Ok(())
    }
    /// A whole playlist in one update. Add as many as possible; it is an error only if none can be
    /// added.
    pub fn enqueue_all(
        &mut self,
        by: &str,
        items: Vec<(QueueItem, ItemPrefs)>,
        ctx: &Ctx,
    ) -> Res<usize> {
        let (mut n, mut last) = (0, None);
        for (i, p) in items {
            match self.insert(Some(by), false, i, p, false, ctx) {
                Ok(()) => n += 1,
                Err(e) => last = Some(e),
            }
        }
        if n == 0 {
            return Err(
                last.unwrap_or_else(|| ApiError::new(ErrorCode::NotFound, "no playable songs"))
            );
        }
        if self.room.phase == RoomPhase::Idle && self.flows(ctx) {
            self.advance(ctx, false);
        }
        self.changed();
        Ok(n)
    }
    /// Whether this person can request another song now. `waiting` is their songs still importing
    /// that will be queued automatically.
    /// The limit applies to members and guests; the room owner, screens on the host and the host of
    /// an online room are exempt.
    pub fn may_queue(
        &self,
        by: Option<&str>,
        trusted: bool,
        profile: Option<&Profile>,
        waiting: usize,
        ctx: &Ctx,
    ) -> Res<()> {
        if self.room.queue.len() >= MAX_QUEUE {
            return err(ErrorCode::QueueFull, "queue is full");
        }
        let account = profile.is_some_and(|p| p.role == Role::Member);
        if (trusted && !account)
            || by.is_some_and(|b| self.is_host(b))
            || profile.is_some_and(|p| p.role == Role::Owner)
        {
            return Ok(());
        }
        if ctx.party.max_queue.is_some_and(|n| self.room.queue.len() + waiting >= n as usize) {
            return err(ErrorCode::QueueFull, "queue is full");
        }
        // Someone who can pause requests is not affected, but guests always have to wait; otherwise
        // it would have no effect when open to everyone.
        if self.room.queue_locked
            && (ctx.party.can_lock == PartyLevel::Owner
                || !(account || by.is_some_and(|b| self.can_manage(b))))
        {
            return err(ErrorCode::QueueLocked, "queue is locked");
        }
        let who = profile.map_or("", |p| p.id.as_str());
        // People who are not signed in can change names at will, so everything requested from the
        // same connection or address counts.
        let origin = by.and_then(|b| Some((b, self.conns.get(b)?.from.as_ref()?)));
        let mine = self
            .room
            .queue
            .iter()
            .filter(|i| i.job_id.as_ref().is_none_or(|j| !self.stuck.contains(j)))
            .filter(|i| {
                i.requested_by.as_ref().is_some_and(|p| p.id == who)
                    || origin.is_some_and(|(b, from)| {
                        self.origins.get(&i.id).is_some_and(|o| o.0 == b || &o.1 == from)
                    })
            })
            .count();
        let own = ctx.voices.limit(who).filter(|_| account);
        let max = match own {
            Some(0) => None,
            Some(n) => Some(n),
            None => ctx.party.max_per_person,
        };
        if let Some(max) = max
            && mine + waiting >= max as usize
        {
            let name = profile.map(|p| p.name.clone());
            let text = format!(
                "{} can have {max} waiting songs",
                name.as_deref().filter(|_| own.is_some()).unwrap_or("everyone")
            );
            return Err(ApiError {
                limit: Some(Box::new(LimitHit { max, personal: own.is_some(), name })),
                ..ApiError::new(ErrorCode::QueueLimit, text)
            });
        }
        Ok(())
    }
    /// Whether sung songs may be kept in the library: a screen on the host, or someone who can
    /// import into the library.
    fn may_keep(&self, id: &str, ctx: &Ctx) -> bool {
        let me = self.member(id).and_then(|m| m.profile.as_ref());
        match me.map(|p| p.role) {
            Some(Role::Owner) => true,
            Some(Role::Member) => ctx.party.can_import != PartyLevel::Owner,
            _ => {
                ctx.party.can_import == PartyLevel::Everyone
                    || me.is_none() && self.is_local && self.is_host(id)
            }
        }
    }
    /// A given person who is in the room now and can request songs.
    pub fn present(&self, profile: &str) -> Option<&Member> {
        self.room.members.iter().find(|m| {
            m.connected
                && m.kind != ClientKind::Viewer
                && m.profile.as_ref().is_some_and(|p| p.id == profile)
        })
    }
    fn insert(
        &mut self,
        by: Option<&str>,
        trusted: bool,
        item: QueueItem,
        prefs: ItemPrefs,
        next: bool,
        ctx: &Ctx,
    ) -> Res<()> {
        let who = item.requested_by.as_ref().map(|p| p.id.clone()).unwrap_or_default();
        self.may_queue(by, trusted, item.requested_by.as_ref(), 0, ctx)?;
        ctx.party.check_length(item.requested_by.as_ref(), item.song.duration_ms)?;
        if !ctx.party.allow_duplicates && self.room.queue.iter().any(|i| i.song.id == item.song.id)
        {
            return err(ErrorCode::QueueDuplicate, "song is already in the queue");
        }
        if let Some(by) = by
            && next
        {
            self.need(by, ctx.party.can_insert, "you cannot put songs first")?;
        }
        let mut item = item;
        // Several people were already chosen at request time: no relay means they mean to sing
        // together, so the room default does not apply.
        let mode = if item.singers.len() > 1 { RoomMode::Local } else { self.room.mode };
        let mut prefs = prefs;
        // Turning recording on at request time is the same as turning it on later.
        if prefs.record_set && item.record {
            for s in item.singers.iter().filter_map(|s| s.profile.as_ref()) {
                if s.id == who || by.is_some_and(|b| self.speaks_for(b, &s.id)) {
                    prefs.accepted.insert(s.id.clone());
                }
            }
        }
        settle(&mut item, &prefs, mode, true, ctx);
        let at = if next {
            0
        } else if ctx.party.fair_queue {
            self.fair_index(&who)
        } else {
            self.room.queue.len()
        };
        if let Some(b) = by
            && let Some(from) = self.conns.get(b).and_then(|c| c.from.clone())
        {
            self.origins.insert(item.id.clone(), (b.into(), from));
        }
        self.prefs.insert(item.id.clone(), prefs);
        if next {
            self.pinned.insert(item.id.clone());
        }
        self.room.queue.insert(at, item);
        Ok(())
    }
    // ---- Songs still being prepared ----
    /// Whether this place is still wanted: it is in the queue, or was just removed and can still be
    /// restored.
    pub fn wants(&self, item: &str, now: f64) -> bool {
        self.queued(item)
            || self
                .undo
                .iter()
                .any(|u| now - u.at < UNDO_PREPARING_MS && u.removed.iter().any(|i| i.id == item))
    }
    pub fn queued(&self, item: &str) -> bool {
        self.room.queue.iter().any(|i| i.id == item)
    }
    /// Songs holding a place: (queue item, import job).
    pub fn preparing(&self) -> Vec<(Id, Id)> {
        self.room
            .queue
            .iter()
            .chain(self.undo.iter().flat_map(|u| &u.removed))
            .filter_map(|i| Some((i.id.clone(), i.job_id.clone()?)))
            .collect()
    }
    /// No longer to be prepared: remove the places too, with no undo.
    pub fn drop_preparing(&mut self, gone: impl Fn(&QueueItem) -> bool) {
        let n = self.room.queue.len();
        let keep = |i: &QueueItem| i.job_id.is_none() || !gone(i);
        self.room.queue.retain(keep);
        for u in &mut self.undo {
            u.removed.retain(keep);
        }
        if n != self.room.queue.len() {
            self.changed();
        }
    }
    /// More is known midway through preparation (title, duration, cover), or it failed or is
    /// retrying.
    pub fn prepared(&mut self, job: &str, song: &Song, failed: bool) {
        if failed {
            self.stuck.insert(job.into());
        } else {
            self.stuck.remove(job);
        }
        let mut hit = false;
        for i in self
            .room
            .queue
            .iter_mut()
            .chain(self.undo.iter_mut().flat_map(|u| &mut u.removed))
            .filter(|i| i.job_id.as_deref() == Some(job))
        {
            // When the job does not know the duration or source, keep what was written at request
            // time.
            let source = if song.source.url.is_none() { &i.song.source } else { &song.source };
            let (title, artist) = if song.title.is_empty() {
                (&i.song.title, &i.song.artist)
            } else {
                (&song.title, &song.artist)
            };
            let s = Song {
                title: title.clone(),
                artist: artist.clone(),
                duration_ms: if song.duration_ms == 0 {
                    i.song.duration_ms
                } else {
                    song.duration_ms
                },
                source: source.clone(),
                ..song.clone()
            };
            if i.song != s {
                i.song = s;
                hit = true;
            }
        }
        if hit {
            self.changed();
        }
    }
    /// Ready to sing: put the song in its original place. Key, singers and other changes made after
    /// the request are all kept. Returns false if the place is gone.
    pub fn fill(&mut self, item: &str, song: Song, ctx: &Ctx) -> Res<bool> {
        let at = self.room.queue.iter().position(|i| i.id == item);
        let Some(i) = at
            .map(|i| &self.room.queue[i])
            .or_else(|| self.undo.iter().flat_map(|u| &u.removed).find(|i| i.id == item))
        else {
            return Ok(false);
        };
        let twice = at.is_some()
            && !ctx.party.allow_duplicates
            && self.room.queue.iter().any(|x| x.id != item && x.song.id == song.id);
        let bad = if twice {
            err(ErrorCode::QueueDuplicate, "song is already in the queue")
        } else {
            ctx.party.check_length(i.requested_by.as_ref(), song.duration_ms)
        };
        if let Err(e) = bad {
            self.drop_preparing(|i| i.id == item);
            return Err(e);
        }
        let (prefs, mode) = (self.prefs_of(item), self.room.mode);
        for i in self
            .room
            .queue
            .iter_mut()
            .chain(self.undo.iter_mut().flat_map(|u| &mut u.removed))
            .filter(|i| i.id == item)
        {
            (i.song, i.job_id) = (song.clone(), None);
            i.scoring &= song.mode == ImportMode::Full;
            settle(i, &prefs, if i.singers.len() > 1 { RoomMode::Local } else { mode }, true, ctx);
        }
        if at.is_some() && self.room.phase == RoomPhase::Idle && self.flows(ctx) {
            self.advance(ctx, false);
        }
        self.changed();
        Ok(true)
    }
    /// Remember the current queue so it can be restored later.
    fn remember(&mut self, by: &str, removed: Vec<QueueItem>) {
        if self.undo.len() >= UNDO_STEPS {
            self.undo.remove(0);
        }
        self.undo.push(Undo {
            by: by.into(),
            at: crate::util::now_ms(),
            order: self.room.queue.iter().map(|i| i.id.clone()).collect(),
            removed,
            pinned: self.pinned.clone(),
        });
        self.room.can_undo = true;
        self.prune_prefs();
    }
    /// Personal preferences are kept until undo is no longer possible.
    fn prune_prefs(&mut self) {
        let keep: HashSet<&Id> = self
            .room
            .queue
            .iter()
            .chain(&self.room.current)
            .map(|i| &i.id)
            .chain(self.undo.iter().flat_map(|u| u.removed.iter().map(|i| &i.id)))
            .collect();
        self.prefs.retain(|k, _| keep.contains(k));
        self.pinned.retain(|k| keep.contains(k));
        self.origins.retain(|k, _| keep.contains(k));
    }
    fn undo(&mut self, id: &str) -> Res<()> {
        let Some(u) = self.undo.last() else { return err(ErrorCode::NotFound, "nothing to undo") };
        if u.by != id {
            self.need(id, self.room.party.can_reorder, "you cannot undo this")?;
            if !u.removed.is_empty() {
                self.need(id, self.room.party.can_clear, "you cannot undo this")?;
            }
        }
        let Some(u) = self.undo.pop() else { return Ok(()) };
        self.pinned.retain(|p| !u.order.contains(p));
        self.pinned.extend(u.pinned);
        // Songs requested afterwards are appended; ones already sung do not come back.
        let mut have = std::mem::take(&mut self.room.queue);
        have.extend(u.removed);
        for x in &u.order {
            if let Some(i) = have.iter().position(|i| i.id == *x) {
                self.room.queue.push(have.remove(i));
            }
        }
        self.room.queue.append(&mut have);
        self.room.can_undo = !self.undo.is_empty();
        Ok(())
    }

    // ---- Commands ----
    /// What watchers (including read-only tokens) may do. Every command passes through here before
    /// running.
    pub fn may_send(&self, id: &str, m: &ClientMessage) -> Res<()> {
        use ClientMessage as M;
        let Some(who) = self.member(id) else {
            return err(ErrorCode::Unauthorized, "not in this room");
        };
        let ok = who.kind != ClientKind::Viewer
            || match m {
                M::Reaction { .. } | M::Signal { .. } | M::Ping { .. } => true,
                M::SetMember { member_id, order, ready, .. } => {
                    member_id.as_ref().is_none_or(|m| m == id)
                        && order.is_none()
                        && ready != &Some(true)
                }
                _ => false,
            };
        if ok { Ok(()) } else { err(ErrorCode::Forbidden, "viewers cannot change anything") }
    }
    /// Songs still importing for someone who was just removed must not be added.
    pub fn is_blocked(&self, profile: &str, now: f64) -> bool {
        self.blocked.iter().any(|b| b.0 == profile && b.1 > now)
    }
    /// Change the room code. People inside are not affected and get the new code from the room
    /// state.
    pub fn set_code(&mut self, code: String) {
        self.old_codes.push(std::mem::replace(&mut self.room.code, code));
        if self.old_codes.len() > 5 {
            self.old_codes.remove(0);
        }
        self.changed();
    }
    /// Someone who was just here reconnects with the current or a previous room code: the reconnect
    /// key and account must both match.
    pub fn returning(&self, code: &str, resume: &str, profile: &str) -> bool {
        (self.room.code == code || self.old_codes.iter().any(|c| c == code))
            && self.conns.iter().any(|(i, c)| {
                c.resume.as_deref() == Some(resume)
                    && self
                        .member(i)
                        .and_then(|m| m.profile.as_ref())
                        .is_some_and(|p| p.id == profile)
            })
    }
    /// Close connections made with API tokens.
    /// The host turned phone remotes off. A song being sung is not affected, and they are
    /// disconnected after it ends.
    pub fn close_phones(&self) {
        if self.room.phase == RoomPhase::Singing {
            return;
        }
        for c in self
            .conns
            .values()
            .filter(|c| c.phone && c.lost_at.is_none() && !c.out.closed.is_cancelled())
        {
            c.out.dismiss(ApiError::new(
                ErrorCode::FeatureDisabled,
                "phone_remote is disabled in settings",
            ));
        }
    }
    pub fn close_api(&self) {
        for c in self.conns.values().filter(|c| c.api) {
            c.out.close();
        }
    }
    /// Handle messages that do not need the database.
    pub fn apply(&mut self, id: &str, m: ClientMessage, ctx: &Ctx) -> Res<()> {
        use ClientMessage as M;
        let now = ctx.now;
        let Some(kind) = self.member(id).map(|m| m.kind) else {
            return err(ErrorCode::Unauthorized, "not in this room");
        };
        self.may_send(id, &m)?;
        let m = if self.together() {
            match self.apply_together(id, m, ctx)? {
                Some(m) => m,
                None => return Ok(()),
            }
        } else {
            m
        };
        match m {
            M::Hello { .. }
            | M::Ping { .. }
            | M::Enqueue { .. }
            | M::EnqueuePlaylist { .. }
            | M::SaveQueue { .. }
            | M::CloseRoom
            | M::SetPhoneMic { .. }
            | M::Finished { .. } => return err(ErrorCode::InvalidInput, "unexpected message"),
            M::Play => {
                // Pressing play may skip someone's score or start someone else's song.
                match self.room.phase {
                    RoomPhase::Idle | RoomPhase::Singing => {}
                    RoomPhase::Ready => self.need_control(id, ctx)?,
                    RoomPhase::Result => self.need_disrupt(id, ctx)?,
                }
                match self.room.phase {
                    RoomPhase::Idle | RoomPhase::Result => {
                        self.advance(ctx, true);
                        if self.room.current.is_none() {
                            if !self.room.queue.is_empty() {
                                self.changed();
                                return err(
                                    ErrorCode::SongNotReady,
                                    "the songs in the queue are still being prepared",
                                );
                            }
                            return err(ErrorCode::NotFound, "queue is empty");
                        }
                        self.start(now);
                    }
                    RoomPhase::Ready => self.start(now),
                    RoomPhase::Singing => {
                        if self.room.transport.playing {
                            return Ok(());
                        }
                        self.need_control(id, ctx)?;
                        self.broken = false;
                        self.room.transport.at = now;
                        self.room.transport.playing = true;
                        self.command_at = now;
                        self.transport_changed(None);
                        return Ok(());
                    }
                }
                self.changed();
            }
            M::Pause => {
                self.need_control(id, ctx)?;
                self.pause(now);
            }
            M::Restart => {
                self.need_disrupt(id, ctx)?;
                if self.room.current.is_none() {
                    return err(ErrorCode::NotFound, "nothing is playing");
                }
                // The lyrics were edited while singing; only singing again assigns by the new
                // lines.
                if self.room.phase == RoomPhase::Result
                    && let Some(c) = &mut self.room.current
                    && c.relay.is_some()
                {
                    divide(c, RoomMode::Local, ctx);
                }
                self.anchor(0.0, now);
                self.start(now);
                self.changed();
            }
            M::Skip => {
                self.need_disrupt(id, ctx)?;
                if self.room.current.is_none() {
                    return err(ErrorCode::NotFound, "nothing is playing");
                }
                if !self.cut_short(ctx) {
                    self.advance(ctx, false);
                }
                self.changed();
            }
            M::DismissResult => {
                if self.room.phase != RoomPhase::Result {
                    return Ok(());
                }
                self.need_disrupt(id, ctx)?;
                self.advance(ctx, false);
                self.changed();
            }
            M::Seek { position_ms } => {
                self.need_disrupt(id, ctx)?;
                let Some(c) = &self.room.current else {
                    return err(ErrorCode::NotFound, "nothing is playing");
                };
                if !position_ms.is_finite() {
                    return err(ErrorCode::InvalidInput, "bad position");
                }
                let p = position_ms.clamp(0.0, c.song.duration_ms as f64);
                self.anchor(p, now);
                self.command_at = now;
                self.stop_collecting();
                self.transport_changed(None);
            }
            M::SetKey { key } => {
                self.need_control(id, ctx)?;
                self.room.transport.key = key.clamp(-12, 12);
                if let Some(c) = &mut self.room.current {
                    c.key = key.clamp(-12, 12);
                }
                self.changed();
            }
            M::SetRate { rate } => {
                self.need_control(id, ctx)?;
                if !rate.is_finite() {
                    return err(ErrorCode::InvalidInput, "bad rate");
                }
                let p = self.position(now);
                self.anchor(p, now);
                self.room.transport.rate = rate.clamp(0.5, 1.5);
                if let Some(c) = &mut self.room.current {
                    c.rate = rate.clamp(0.5, 1.5);
                }
                self.command_at = now;
                self.changed();
            }
            M::SetMix { mix } => {
                self.need_control(id, ctx)?;
                let c = |v: f32| if v.is_finite() { v.clamp(0.0, 1.5) } else { 0.0 };
                let was = self.room.transport.mix.lead;
                self.room.transport.mix = Mix {
                    instrumental: c(mix.instrumental),
                    lead: c(mix.lead),
                    backing: c(mix.backing),
                    mic: c(mix.mic),
                };
                if self.room.transport.mix.lead != was {
                    self.keep_tuning(ctx.party.stage_tuning);
                }
                self.transport_changed(None);
            }
            M::SetLoop { loop_ms } => {
                self.need_disrupt(id, ctx)?;
                if let Some((a, b)) = loop_ms
                    && !(a.is_finite() && b.is_finite() && a >= 0.0 && b - a >= 500.0)
                {
                    return err(ErrorCode::InvalidInput, "loop must be at least 500 ms");
                }
                self.room.transport.loop_ms = loop_ms;
                self.transport_changed(None);
            }
            M::SetGuideVoice { voice } => {
                self.need_control(id, ctx)?;
                self.room.transport.guide_voice = voice;
                self.transport_changed(None);
            }
            M::SetFillIn { on } => {
                self.need_control(id, ctx)?;
                self.room.transport.fill_in = on;
                self.keep_tuning(ctx.party.stage_tuning);
                self.transport_changed(None);
            }
            M::Dequeue { item_id } => {
                let i = self.find(&item_id)?;
                self.need_item(id, &self.room.queue[i], ctx.party.can_clear)?;
                let gone = self.room.queue[i].clone();
                self.remember(id, vec![gone]);
                self.room.queue.remove(i);
                self.changed();
            }
            M::MoveItem { item_id, index } => {
                self.need(id, ctx.party.can_reorder, "you cannot change the order")?;
                let i = self.find(&item_id)?;
                self.remember(id, vec![]);
                self.pinned.insert(item_id);
                let item = self.room.queue.remove(i);
                let to = (index as usize).min(self.room.queue.len());
                self.room.queue.insert(to, item);
                self.changed();
            }
            M::PlayNow { item_id } => {
                self.need(id, ctx.party.can_insert, "you cannot put songs first")?;
                let i = self.find(&item_id)?;
                if self.room.queue[i].job_id.is_some() {
                    return err(ErrorCode::SongNotReady, "song is still being prepared");
                }
                // This would cut off someone's song or score screen, so it needs skip permission.
                if self.room.phase != RoomPhase::Idle {
                    self.need_disrupt(id, ctx)?;
                }
                let item = self.room.queue.remove(i);
                self.rush = Some(item.id.clone());
                self.room.queue.insert(0, item);
                if !self.cut_short(ctx) {
                    self.advance(ctx, true);
                }
                self.changed();
            }
            M::ShuffleQueue => {
                self.need(id, ctx.party.can_reorder, "you cannot change the order")?;
                if self.room.queue.len() < 2 {
                    return Ok(());
                }
                self.remember(id, vec![]);
                self.pinned.clear();
                for i in (1..self.room.queue.len()).rev() {
                    self.room.queue.swap(i, random_below(i as u32 + 1) as usize);
                }
                self.changed();
            }
            M::ClearQueue => {
                self.need(id, ctx.party.can_clear, "you cannot clear the queue")?;
                if self.room.queue.is_empty() {
                    return Ok(());
                }
                let gone = self.room.queue.clone();
                self.remember(id, gone);
                self.room.queue.clear();
                self.changed();
            }
            M::UndoQueue => {
                self.undo(id)?;
                self.changed();
            }
            M::LockQueue { on } => {
                self.need(id, ctx.party.can_lock, "you cannot lock the queue")?;
                self.room.queue_locked = on;
                self.changed();
            }
            M::SetRelay { item_id, relay } => {
                self.need_item(id, self.item(&item_id)?, ctx.party.can_control)?;
                self.may_divide(&item_id)?;
                let (prefs, mode) = (self.prefs_of(&item_id), self.room.mode);
                let item = self.item_mut(&item_id)?;
                if let Some(r) = &relay
                    && r.order == RelayOrder::Custom
                    && !r.plan.is_empty()
                {
                    let lines =
                        ctx.notes.outlines.get(&item.song.id).map_or(r.plan.len(), Outline::len);
                    if r.plan.len() != lines
                        || r.plan.chars().any(|c| Part::from_letter(c).is_none())
                    {
                        return err(ErrorCode::InvalidInput, "the plan does not match the lyrics");
                    }
                }
                // Other division methods are always recomputed, and random differs every time;
                // switching to manual assignment starts from the current division.
                let old = item.relay.take().map(|r| r.plan).unwrap_or_default();
                item.relay = relay.map(|r| Relay {
                    plan: match r.order {
                        RelayOrder::Custom if r.plan.is_empty() => old,
                        RelayOrder::Custom => r.plan,
                        _ => String::new(),
                    },
                    order: r.order,
                });
                // A null here really means singing together; the room default does not apply.
                settle(
                    item,
                    &prefs,
                    if item.relay.is_some() { mode } else { RoomMode::Local },
                    true,
                    ctx,
                );
                if self.is_current(&item_id)
                    && let Some(mut c) = self.room.current.take()
                {
                    self.assign_mics(&mut c);
                    self.room.current = Some(c);
                }
                self.changed();
            }
            M::SetRecord { item_id, on, profile_id } => {
                let item = self.item(&item_id)?;
                let Some(who) = profile_id else {
                    self.need_item(id, item, ctx.party.can_control)?;
                    if on && !keeps(item, &ctx.party) {
                        return err(ErrorCode::Conflict, "this song is deleted after singing");
                    }
                    if on && !ctx.recording {
                        return err(
                            ErrorCode::FeatureDisabled,
                            "recording is disabled in settings",
                        );
                    }
                    // The person turning it on agrees to be recorded, and may also agree for those
                    // they can decide for. People who opted out of the relay are not affected.
                    let me = self
                        .member(id)
                        .and_then(|m| m.profile.as_ref())
                        .map(|p| p.id.clone())
                        .filter(|_| item.relay.is_none());
                    let yes: Vec<Id> = item
                        .singers
                        .iter()
                        .filter_map(|s| s.profile.as_ref())
                        .filter(|p| on && self.speaks_for(id, &p.id))
                        .map(|p| p.id.clone())
                        .collect();
                    let p = self.prefs.entry(item_id.clone()).or_default();
                    p.record_set = true;
                    if let Some(me) = me.filter(|m| yes.contains(m)) {
                        p.refused.remove(&me);
                    }
                    p.accepted.extend(yes);
                    let p = p.clone();
                    let item = self.item_mut(&item_id)?;
                    item.record = on;
                    agree(item, &p, ctx);
                    self.changed();
                    return Ok(());
                };
                if !item.singers.iter().any(|s| s.profile.as_ref().is_some_and(|p| p.id == who)) {
                    return err(ErrorCode::NotFound, "not singing this song");
                }
                let mine =
                    self.member(id).and_then(|m| m.profile.as_ref()).is_some_and(|p| p.id == who);
                // Anyone can opt others out; only the person themselves can turn recording back on.
                if on && !self.speaks_for(id, &who) {
                    return err(ErrorCode::Forbidden, "only the singer can agree to be recorded");
                }
                if on && ctx.notes.unknown.contains(&who) {
                    return err(
                        ErrorCode::Forbidden,
                        "only people with an account or guest name can be recorded",
                    );
                }
                if !on && !mine {
                    self.need_item(id, item, ctx.party.can_control)?;
                }
                let p = self.prefs.entry(item_id.clone()).or_default();
                p.record_set = true;
                if on {
                    p.refused.remove(&who);
                    p.accepted.insert(who);
                } else {
                    p.accepted.remove(&who);
                    p.refused.insert(who);
                }
                let p = p.clone();
                agree(self.item_mut(&item_id)?, &p, ctx);
                self.changed();
            }
            M::UpdateItem { item_id, key, rate, scoring, singers, reactions, keep } => {
                let current = self.room.current.as_ref().is_some_and(|c| c.id == item_id);
                let item = if current {
                    self.room.current.as_ref()
                } else {
                    self.room.queue.get(self.find(&item_id)?)
                };
                let Some(item) = item else {
                    return err(ErrorCode::NotFound, "queue item not found");
                };
                self.need_item(id, item, ctx.party.can_control)?;
                if rate.is_some_and(|r| !r.is_finite()) {
                    return err(ErrorCode::InvalidInput, "bad rate");
                }
                if keep == Some(true) && !self.may_keep(id, ctx) {
                    return err(ErrorCode::Forbidden, "you can only add songs for one time");
                }
                if let Some(s) = &singers
                    && item.relay.is_some()
                    && self.may_divide(&item_id).is_err()
                    && parts(s) != parts(&item.singers)
                {
                    return err(ErrorCode::Conflict, SUNG);
                }
                let p = self.position(now);
                let (prefs, mode, open) =
                    (self.prefs_of(&item_id), self.room.mode, self.may_divide(&item_id).is_ok());
                let i = self.room.queue.iter().position(|i| i.id == item_id);
                let item = if current {
                    self.room.current.as_mut()
                } else {
                    i.and_then(|i| self.room.queue.get_mut(i))
                };
                let Some(item) = item else {
                    return err(ErrorCode::NotFound, "queue item not found");
                };
                if let Some(k) = key {
                    item.key = k.clamp(-12, 12);
                }
                if let Some(r) = rate {
                    item.rate = r.clamp(0.5, 1.5);
                }
                if let Some(s) = scoring {
                    item.scoring = s;
                }
                if let Some(r) = reactions {
                    item.reactions = r;
                }
                if let Some(k) = keep {
                    item.keep = k && item.song.temporary;
                }
                let recast = current && singers.is_some();
                if let Some(s) = singers {
                    item.singers = s;
                    settle(
                        item,
                        &prefs,
                        if item.relay.is_some() { mode } else { RoomMode::Local },
                        open,
                        ctx,
                    );
                }
                if current {
                    let (k, r) = (item.key, item.rate);
                    self.anchor(p, now);
                    self.room.transport.key = k;
                    self.room.transport.rate = r;
                }
                // People joining midway also need a microphone, or they get no pitch or score.
                if recast && let Some(mut c) = self.room.current.take() {
                    self.assign_mics(&mut c);
                    self.room.current = Some(c);
                }
                self.changed();
            }
            // In the local room, `handle_command` writes this to the settings, which sync back.
            M::SetFeedbackGuard { on } => {
                self.need_admin(id)?;
                if !self.is_local {
                    self.set_guard(on);
                    self.changed();
                }
            }
            M::MakeMainStage => {
                if !self.is_local || kind != ClientKind::Stage {
                    return err(
                        ErrorCode::Forbidden,
                        "only a stage of this host can become the main stage",
                    );
                }
                if self.room.host.as_deref() == Some(id) {
                    return Ok(());
                }
                // Continue from the current position; if the original main screen is gone, the song
                // stays where it left off.
                let p = if self.authority().is_some() {
                    self.position(now)
                } else {
                    self.room.transport.position_ms
                };
                self.anchor(p, now);
                self.command_at = now;
                self.main_back = None;
                self.room.host = Some(id.into());
                self.changed();
            }
            M::SetMode { mode } => {
                if !self.can_admin(id) {
                    return err(ErrorCode::Forbidden, "only the host can change the mode");
                }
                let mode = mode_for(mode, self.is_local);
                self.switch_together(mode, ctx)?;
                self.normalize_order();
                if mode == RoomMode::Split {
                    for n in 0..self.room.queue.len() {
                        let p = self.prefs_of(&self.room.queue[n].id);
                        settle(&mut self.room.queue[n], &p, mode, true, ctx);
                    }
                    if self.room.phase == RoomPhase::Ready
                        && let Some(mut c) = self.room.current.take()
                    {
                        let p = self.prefs_of(&c.id);
                        settle(&mut c, &p, mode, true, ctx);
                        self.room.current = Some(c);
                    }
                }
                self.changed();
            }
            M::SetMember { member_id, mic, order, latency_ms, ready, watching, loaded, key } => {
                let other = member_id.filter(|m| m != id);
                self.set_round_member(id, other.as_deref(), ready, watching, loaded, key, ctx)?;
                if let Some(o) = &other {
                    if !self.can_admin(id) {
                        return err(ErrorCode::Forbidden, "only the host can change other members");
                    }
                    if self.member(o).is_none() {
                        return err(ErrorCode::NotFound, "member not found");
                    }
                    if mic == Some(true) {
                        return err(
                            ErrorCode::Forbidden,
                            "only the member can turn on their microphone",
                        );
                    }
                    if latency_ms.is_some() {
                        return err(ErrorCode::Forbidden, "latency is measured by the member");
                    }
                }
                // Order decides who is in the call and the relay turn: singers may only change
                // their own when there is no song, and not when one is about to start.
                let own = matches!(kind, ClientKind::Stage | ClientKind::Singer)
                    && matches!(self.room.phase, RoomPhase::Idle | RoomPhase::Result);
                if order.is_some() && !own && !self.can_admin(id) {
                    return err(ErrorCode::Forbidden, "only the host can change the order");
                }
                let id = other.as_deref().unwrap_or(id);
                if latency_ms.is_some_and(|l| !(0.0..=5000.0).contains(&l)) {
                    return err(ErrorCode::InvalidInput, "latency must be 0-5000 ms");
                }
                if let Some(to) = order {
                    // Move to the given position, with the others shifting in turn, so the order is
                    // always consecutive without duplicates.
                    let mut ids: Vec<(u8, Id)> = self
                        .room
                        .members
                        .iter()
                        .filter(|m| m.id != id)
                        .map(|m| (m.order, m.id.clone()))
                        .collect();
                    ids.sort();
                    let mut ids: Vec<Id> = ids.into_iter().map(|x| x.1).collect();
                    ids.insert((to as usize).min(ids.len()), id.to_string());
                    for (n, x) in ids.iter().enumerate() {
                        if let Some(m) = self.member_mut(x) {
                            m.order = n.min(255) as u8;
                        }
                    }
                }
                if let Some(m) = self.member_mut(id) {
                    if let Some(on) = mic {
                        m.mic = on;
                    }
                    if latency_ms.is_some() {
                        m.latency_ms = latency_ms;
                    }
                }
                self.changed();
            }
            M::RemoveMember { member_id } => {
                // In the local room, only this computer's stage or the owner may remove people.
                let ok = self.role(id) == Role::Owner || self.room.host.as_deref() == Some(id);
                if !ok {
                    return err(ErrorCode::Forbidden, "only the host can remove members");
                }
                if member_id == id {
                    return err(ErrorCode::InvalidInput, "cannot remove yourself");
                }
                let Some(m) = self.member(&member_id) else {
                    return err(ErrorCode::NotFound, "member not found");
                };
                if self.role(&member_id) == Role::Owner {
                    return err(ErrorCode::Forbidden, "the owner cannot be removed");
                }
                let mut keys: Vec<String> = m.profile.iter().map(|p| p.id.clone()).collect();
                if let Some(c) = self.conns.get(&member_id) {
                    keys.extend(c.resume.clone());
                    c.out.dismiss(ApiError::new(ErrorCode::RemovedFromRoom, "removed by the host"));
                }
                self.blocked.extend(keys.into_iter().map(|k| (k, now + BLOCK_MS)));
                self.remove_member(&member_id);
                self.elect_host(now);
                self.changed();
            }
            M::AssignMic { mic_id, profile_id } => {
                let me = self.member(id).and_then(|m| m.profile.as_ref()).map(|p| p.id.clone());
                let holder =
                    self.room.mics.iter().find(|m| m.id == mic_id).map(|m| m.profile_id.clone());
                let Some(holder) = holder else {
                    return err(ErrorCode::NotFound, "microphone not found");
                };
                // A guest may only take a free microphone for themselves or release their own.
                let own = (holder.is_none() && profile_id.is_some() && profile_id == me)
                    || (holder.is_some() && holder == me && profile_id.is_none());
                if !own {
                    self.need_manage(id)?;
                }
                for m in &mut self.room.mics {
                    if m.id == mic_id {
                        m.profile_id = profile_id.clone();
                    } else if profile_id.is_some() && m.profile_id == profile_id {
                        m.profile_id = None;
                    }
                }
                if let (Some(p), Some(c)) = (&profile_id, &mut self.room.current) {
                    let mine = c
                        .singers
                        .iter()
                        .position(|s| s.profile.as_ref().is_some_and(|x| &x.id == p));
                    if let Some(i) = mine {
                        let old = c.singers[i].mic_id.replace(mic_id.clone());
                        for (j, s) in c.singers.iter_mut().enumerate() {
                            if self.room.shared_mic {
                                s.mic_id = Some(mic_id.clone());
                            } else if j != i && s.mic_id.as_deref() == Some(&mic_id) {
                                s.mic_id = old.clone();
                            }
                        }
                    }
                }
                self.changed();
            }
            M::SingNow { replace } => {
                self.need(id, ctx.party.can_sing, "you cannot take over this song")?;
                if self.room.mode != RoomMode::Local
                    || !matches!(self.room.phase, RoomPhase::Ready | RoomPhase::Singing)
                {
                    return err(ErrorCode::Conflict, "nothing to take over");
                }
                let Some(me) = self.member(id).and_then(|m| m.profile.clone()) else {
                    return err(ErrorCode::Unauthorized, "sign in first");
                };
                let Some(mut c) = self.room.current.clone() else {
                    return err(ErrorCode::NotFound, "no song");
                };
                if c.singers.iter().any(|s| s.profile.as_ref().is_some_and(|p| p.id == me.id)) {
                    return Ok(());
                }
                let one = c.singers.first().and_then(|s| s.mic_id.clone()).filter(|m| {
                    c.singers.len() > 1 && c.singers.iter().all(|s| s.mic_id.as_ref() == Some(m))
                });
                match replace {
                    Some(part) if !c.singers.is_empty() => {
                        let only = c.singers.len() == 1;
                        let Some(s) = c.singers.iter_mut().find(|s| only || s.part == part) else {
                            return err(ErrorCode::NotFound, "nobody sings this part");
                        };
                        // Phones belong only to their owners; someone with their own microphone
                        // uses it, and the rest is reassigned below.
                        let keep = one.is_some()
                            || (!self
                                .room
                                .mics
                                .iter()
                                .any(|m| m.enabled && m.profile_id.as_ref() == Some(&me.id))
                                && !self.room.mics.iter().any(|m| {
                                    m.device_id == PHONE && Some(&m.id) == s.mic_id.as_ref()
                                }));
                        if !keep {
                            s.mic_id = None;
                        }
                        (s.profile, s.member_id) = (Some(me), Some(id.into()));
                    }
                    _ => {
                        if c.relay.is_some() {
                            self.may_divide(&c.id)?;
                        }
                        let Some(part) = Part::EACH
                            .into_iter()
                            .take(if c.relay.is_some() { 8 } else { 4 })
                            .find(|p| c.singers.iter().all(|s| s.part != *p))
                        else {
                            return err(ErrorCode::Conflict, "too many people are singing already");
                        };
                        c.singers.push(SingerSlot {
                            part,
                            profile: Some(me),
                            mic_id: one,
                            member_id: Some(id.into()),
                        });
                    }
                }
                let (prefs, open) = (self.prefs_of(&c.id), self.may_divide(&c.id).is_ok());
                settle(&mut c, &prefs, RoomMode::Local, open, ctx);
                self.assign_mics(&mut c);
                self.room.current = Some(c);
                self.changed();
            }
            M::SetMicFx { mic_id, fx } => {
                self.need_mic(id, &mic_id)?;
                let fx = fx.clamped();
                let me = self.member(id).and_then(|m| m.profile.as_ref()).map(|p| p.id.clone());
                match self.borrowed.get_mut(&mic_id) {
                    // A singer adjusting their own effects is saved to their personal settings;
                    // adjustments by others last only until this song ends.
                    Some(b) if me.as_ref() == Some(&b.by) => {
                        b.applied = fx.clone();
                        ctx.voices.edit(&b.by, fx.clone());
                    }
                    Some(_) => {}
                    None => self.mics_dirty = true,
                }
                if let Some(m) = self.room.mics.iter_mut().find(|m| m.id == mic_id) {
                    m.fx = fx;
                }
                self.changed();
            }
            M::SetMicGain { mic_id, gain_db } => {
                self.need_mic(id, &mic_id)?;
                if !gain_db.is_finite() {
                    return err(ErrorCode::InvalidInput, "bad gain");
                }
                if let Some(m) = self.room.mics.iter_mut().find(|m| m.id == mic_id) {
                    m.gain_db = gain_db.clamp(-60.0, 24.0);
                }
                self.mics_dirty = true;
                self.changed();
            }
            M::Reaction { emoji } => {
                // Only codes are accepted, so no text can be put on the stage.
                if !REACTIONS.contains(&emoji.as_str()) {
                    return err(ErrorCode::InvalidInput, "unknown reaction");
                }
                if !self.takes_reactions(ctx) || !self.may_react(id, now) {
                    return Ok(());
                }
                self.broadcast(
                    &ServerMessage::Reaction { member_id: id.into(), emoji },
                    true,
                    None,
                );
            }
            M::Signal { to, data } => {
                if data.len() > 64 * 1024 {
                    return err(ErrorCode::InvalidInput, "signal is too large");
                }
                if to == id || !self.send_to(&to, &ServerMessage::Signal { from: id.into(), data })
                {
                    return err(ErrorCode::NotFound, "member is not connected");
                }
            }
            M::Position { position_ms, playing } => {
                if !matches!(kind, ClientKind::Stage | ClientKind::Singer) {
                    return err(ErrorCode::Forbidden, "only the stage reports position");
                }
                if (self.is_local && ctx.native) || !self.is_authority(id) {
                    return Ok(());
                }
                self.report_position(Some(id), position_ms, playing, now);
            }
            M::Pitch { part, mut frames } => {
                need_performer(kind)?;
                clean(&mut frames);
                if !frames.is_empty() {
                    self.broadcast(
                        &ServerMessage::Pitch { member_id: Some(id.into()), part, frames },
                        true,
                        Some(id),
                    );
                }
            }
            M::Live { mut score } => {
                need_performer(kind)?;
                if !score.total.is_finite() {
                    return err(ErrorCode::InvalidInput, "bad score");
                }
                score.total = score.total.clamp(0.0, 100.0);
                score.techniques.truncate(64);
                self.broadcast(
                    &ServerMessage::Live { member_id: Some(id.into()), score },
                    true,
                    Some(id),
                );
            }
        }
        Ok(())
    }
    /// The microphone's current user, or someone who can manage the room.
    fn need_mic(&self, id: &str, mic: &str) -> Res<()> {
        let Some(m) = self.room.mics.iter().find(|m| m.id == mic) else {
            return err(ErrorCode::NotFound, "microphone not found");
        };
        let me = self.member(id).and_then(|m| m.profile.as_ref()).map(|p| p.id.as_str());
        let is_me = |p: Option<&str>| p.is_some() && p == me;
        let singing = self.room.current.iter().flat_map(|c| &c.singers).any(|s| {
            s.mic_id.as_deref() == Some(mic)
                && (s.member_id.as_deref() == Some(id)
                    || is_me(s.profile.as_ref().map(|p| p.id.as_str())))
        });
        if singing || is_me(m.profile_id.as_deref()) || self.can_manage(id) {
            Ok(())
        } else {
            err(ErrorCode::Forbidden, "not your microphone")
        }
    }
    /// Make microphone effects match the current singers: use the singer's own while ready and
    /// singing, and restore afterwards. Call after every action.
    pub fn sync_fx(&mut self, ctx: &Ctx) {
        let on = matches!(self.room.phase, RoomPhase::Ready | RoomPhase::Singing);
        let want: HashMap<String, (Id, VoiceFx)> = self
            .room
            .current
            .iter()
            .filter(|_| on)
            .flat_map(|c| &c.singers)
            .filter_map(|s| {
                let p = s.profile.as_ref()?;
                Some((s.mic_id.clone()?, (p.id.clone(), ctx.voices.get(&p.id)?)))
            })
            .collect();
        if want.is_empty() && self.borrowed.is_empty() {
            return;
        }
        let mut hit = false;
        for m in &mut self.room.mics {
            match (want.get(&m.id), self.borrowed.get(&m.id)) {
                (Some((by, fx)), b) if b.is_none_or(|b| b.by != *by || b.applied != *fx) => {
                    let base = b.map_or_else(|| m.fx.clone(), |b| b.base.clone());
                    self.borrowed.insert(
                        m.id.clone(),
                        Borrowed { by: by.clone(), applied: fx.clone(), base },
                    );
                    m.fx = fx.clone();
                    hit = true;
                }
                (None, Some(b)) => {
                    m.fx = b.base.clone();
                    self.borrowed.remove(&m.id);
                    hit = true;
                }
                _ => {}
            }
        }
        if hit {
            self.changed();
        }
    }
    /// The microphones' own settings, without the effects singers temporarily apply.
    pub fn base_mics(&self) -> Vec<MicConfig> {
        self.room
            .mics
            .iter()
            .filter(|m| m.device_id != PHONE)
            .map(|m| MicConfig {
                fx: self.borrowed.get(&m.id).map_or(&m.fx, |b| &b.base).clone(),
                ..m.clone()
            })
            .collect()
    }
    fn item(&self, id: &str) -> Res<&QueueItem> {
        self.room
            .current
            .iter()
            .chain(&self.room.queue)
            .find(|i| i.id == id)
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "queue item not found"))
    }
    fn item_mut(&mut self, id: &str) -> Res<&mut QueueItem> {
        self.room
            .current
            .iter_mut()
            .chain(&mut self.room.queue)
            .find(|i| i.id == id)
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "queue item not found"))
    }
    fn is_current(&self, id: &str) -> bool {
        self.room.current.as_ref().is_some_and(|c| c.id == id)
    }
    /// Which item a score's `take` refers to, including the one just sung. `take` is the item id
    /// plus an id for this run; older scores have only the item id.
    pub fn sung_item(&self, take: &str) -> Option<&QueueItem> {
        self.room.current.iter().chain(&self.last).chain(self.history.iter().map(|h| &h.item)).find(
            |i| {
                take.strip_prefix(i.id.as_str()).is_some_and(|r| r.is_empty() || r.starts_with('-'))
            },
        )
    }
    /// The room owner allows it, and nobody preparing or singing has turned it off.
    fn takes_reactions(&self, ctx: &Ctx) -> bool {
        let sung = matches!(self.room.phase, RoomPhase::Ready | RoomPhase::Singing);
        ctx.party.reactions != ReactionLevel::Off
            && !(sung && self.room.current.as_ref().is_some_and(|c| !c.reactions))
    }
    /// Reactions sent too fast are ignored.
    fn may_react(&mut self, id: &str, now: f64) -> bool {
        let Some(c) = self.conns.get_mut(id) else { return false };
        let (left, at) = c.reactions;
        let left = (left + (now - at).max(0.0) / 1000.0 * REACTIONS_PER_S).min(REACTION_BURST);
        let ok = left >= 1.0;
        c.reactions = (if ok { left - 1.0 } else { left }, now);
        ok
    }
    fn prefs_of(&self, item: &str) -> ItemPrefs {
        self.prefs.get(item).cloned().unwrap_or_default()
    }
    /// Whether this member may consent to recording on behalf of this person: only the person
    /// themselves can. People without a phone use the host's screen. `mayRecord` in
    /// `web/src/app/queue/queue.ts` is the same rule.
    fn speaks_for(&self, member: &str, who: &str) -> bool {
        let Some(m) = self.member(member) else { return false };
        let is = |m: &Member| m.profile.as_ref().is_some_and(|p| p.id == who);
        is(m)
            || (self.is_local
                && m.kind == ClientKind::Stage
                && !self.room.members.iter().any(|x| x.connected && x.id != member && is(x)))
    }
    /// This person turned off "Save recordings": songs already requested no longer record them, and
    /// for the one being sung, what has been recorded is discarded too.
    pub fn stop_recording(&mut self, who: &str) {
        let mut hit = false;
        for i in self
            .room
            .current
            .iter_mut()
            .chain(&mut self.room.queue)
            .chain(&mut self.last)
            .chain(self.undo.iter_mut().flat_map(|u| &mut u.removed))
        {
            if !i.singers.iter().any(|s| s.profile.as_ref().is_some_and(|p| p.id == who)) {
                continue;
            }
            let p = self.prefs.entry(i.id.clone()).or_default();
            p.accepted.remove(who);
            p.refused.insert(who.into());
            if !i.unrecorded.iter().any(|x| x == who) {
                i.unrecorded.push(who.into());
            }
            if !p.record_set && i.recorded().next().is_none() {
                i.record = false;
            }
            hit = true;
        }
        if hit {
            self.changed();
        }
    }
    /// Lines cannot be reassigned after singing starts, or scores already computed would no longer
    /// match.
    fn may_divide(&self, item: &str) -> Res<()> {
        if self.is_current(item) && !matches!(self.room.phase, RoomPhase::Ready) {
            err(ErrorCode::Conflict, SUNG)
        } else {
            Ok(())
        }
    }
    /// Songs that have a relay and may need reassigning.
    pub fn relays(&self, song: &str) -> bool {
        self.room
            .current
            .iter()
            .chain(&self.room.queue)
            .any(|i| i.song.id == song && i.relay.is_some())
    }
    /// The lyrics changed. Keep the existing assignment when the line count is the same; the song
    /// being sung stays as it is.
    pub fn lyrics_changed(&mut self, song: &str, ctx: &Ctx) {
        let Some(lines) = ctx.notes.outlines.get(song).map(Outline::len) else { return };
        let ids: Vec<Id> = self
            .room
            .current
            .iter()
            .chain(&self.room.queue)
            .filter(|i| {
                i.song.id == song
                    && i.relay.as_ref().is_some_and(|r| r.plan.len() != lines)
                    && self.may_divide(&i.id).is_ok()
            })
            .map(|i| i.id.clone())
            .collect();
        for i in &ids {
            let p = self.prefs_of(i);
            if let Ok(i) = self.item_mut(i) {
                settle(i, &p, RoomMode::Local, true, ctx);
            }
        }
        if !ids.is_empty() {
            self.changed();
        }
    }
    fn find(&self, item: &str) -> Res<usize> {
        self.room
            .queue
            .iter()
            .position(|i| i.id == item)
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "queue item not found"))
    }

    /// The stage reports the real position. `playing=false` means it is still loading or buffering:
    /// only correct the position, without changing the user's intent to play.
    pub fn report_position(
        &mut self,
        from: Option<&str>,
        position_ms: f64,
        playing: bool,
        now: f64,
    ) {
        if self.room.phase != RoomPhase::Singing || !position_ms.is_finite() {
            return;
        }
        // No sound yet; the engine is waiting at the start.
        if self.position(now) < 0.0 {
            return;
        }
        let drift = position_ms - self.position(now);
        let back = self.main_back.is_some_and(|t| self.command_at <= t);
        if now - self.command_at < SETTLE_MS && drift.abs() > 400.0 && !(back && playing) {
            return;
        }
        if !self.room.transport.playing && playing {
            return;
        }
        if playing {
            self.main_back = None;
        }
        self.anchor(position_ms, now);
        if drift.abs() > 15.0 || now - self.last_broadcast > 5000.0 {
            self.last_broadcast = now;
            self.transport_changed(from);
        }
    }

    /// Pause in place when the audio device is unplugged.
    pub fn pause_for_device(&mut self, now: f64) {
        if self.room.phase != RoomPhase::Singing || !self.room.transport.playing {
            return;
        }
        let p = self.position(now);
        self.anchor(p, now);
        self.room.transport.playing = false;
        self.transport_changed(None);
    }
    /// This song failed to load: stop in place for someone to handle it, without auto-starting or
    /// auto-skipping, so the whole queue is not run through. Pressing play tries again.
    pub fn hold_for_load(&mut self, item: &str, now: f64) {
        if self.room.current.as_ref().is_none_or(|c| c.id != item) {
            return;
        }
        if self.room.phase == RoomPhase::Ready {
            self.hold = true;
            self.timer = None;
        }
        self.broken = true;
        self.pause_for_device(now);
    }
    /// After sleep or a clock adjustment: the song stays where it was and all deadlines shift with
    /// it. After sleep, pause first so the speakers do not suddenly play.
    pub fn resync(&mut self, last: f64, now: f64, gap: Gap) {
        let t = &self.room.transport;
        // The stage may have already reported a position after waking.
        let p = if t.playing && t.at < last { t.position_at(last) } else { t.position_ms };
        if self.room.phase == RoomPhase::Singing && t.playing {
            self.anchor(p, now);
            if gap.slept {
                self.room.transport.playing = false;
                self.command_at = now;
            }
        }
        if !gap.slept {
            self.command_at += gap.shift;
        }
        if let Some((_, at)) = &mut self.timer {
            *at += gap.shift;
        }
        for c in self.conns.values_mut() {
            if let Some(t) = &mut c.lost_at {
                *t += gap.shift;
            }
        }
        if let Some(t) = &mut self.empty_since {
            *t += gap.shift;
        }
        for b in &mut self.blocked {
            b.1 += gap.shift;
        }
        if gap.slept && self.room.phase != RoomPhase::Singing {
            self.hold = self.room.phase == RoomPhase::Ready;
            self.timer = None;
        }
        self.transport_changed(None);
    }
    /// Someone went back to sing again or paused: stop waiting to collect scores and end this song.
    fn stop_collecting(&mut self) {
        if matches!(self.timer, Some((Timer::Collect, _))) {
            self.timer = None;
        }
        (self.cut, self.rush) = (false, None);
    }

    // ---- Scores ----
    /// Check and complete scores sent by a client. Returns the queue item they belong to and the
    /// cleaned-up scores.
    pub fn prepare_results(
        &self,
        id: Option<&str>,
        list: Vec<Performance>,
        ctx: &Ctx,
    ) -> Res<(QueueItem, Vec<Performance>)> {
        if list.len() > 8 {
            return err(ErrorCode::InvalidInput, "too many results");
        }
        let own = id.and_then(|i| self.member(i)).and_then(|m| m.profile.clone());
        if let Some(i) = id
            && !self
                .member(i)
                .is_some_and(|m| matches!(m.kind, ClientKind::Stage | ClientKind::Singer))
        {
            return err(ErrorCode::Forbidden, "only performers send results");
        }
        let live = self
            .room
            .current
            .as_ref()
            .filter(|_| matches!(self.room.phase, RoomPhase::Singing | RoomPhase::Result));
        // Scores arriving after the song has changed are attributed to the previous song.
        let belongs = |i: &QueueItem| list.iter().all(|p| p.song_id == i.song.id);
        let Some(item) = live
            .filter(|i| belongs(i))
            .or(self.last.as_ref().filter(|i| belongs(i) && !list.is_empty()))
        else {
            return err(ErrorCode::Conflict, "result does not match the current song");
        };
        let stage = id.is_none_or(|i| {
            self.is_authority(i) || self.member(i).is_some_and(|m| m.kind == ClientKind::Stage)
        });
        let same = live.is_some_and(|l| l.id == item.id);
        // When singing together, everyone has their own key, and people who did not take part
        // cannot submit scores.
        if self.together()
            && !list.is_empty()
            && !id.is_some_and(|i| item.singers.iter().any(|s| s.member_id.as_deref() == Some(i)))
        {
            return err(ErrorCode::Forbidden, "you did not sing this song");
        }
        let own_key =
            id.filter(|_| self.together()).and_then(|i| self.member(i)).and_then(|m| m.key);
        let out = list
            .into_iter()
            .map(|mut p| {
                let slot = item
                    .singers
                    .iter()
                    .find(|s| {
                        p.profile_id.is_some()
                            && s.profile.as_ref().map(|x| &x.id) == p.profile_id.as_ref()
                    })
                    .or_else(|| item.singers.iter().find(|s| s.part == p.part))
                    .or(item.singers.first());
                // A stage may only record under this song's singers; anyone else only under
                // themselves.
                let who = if stage { slot.and_then(|s| s.profile.clone()) } else { own.clone() };
                p.profile_id = who.map(|w| w.id);
                p.partners = item
                    .singers
                    .iter()
                    .filter_map(|s| s.profile.as_ref().map(|x| x.id.clone()))
                    .filter(|x| Some(x) != p.profile_id.as_ref())
                    .collect();
                if same {
                    p.key = own_key.unwrap_or(self.room.transport.key);
                    p.rate = self.room.transport.rate;
                } else {
                    p.key = if self.together() { p.key.clamp(-12, 12) } else { item.key };
                    p.rate = item.rate;
                }
                p.room_id = Some(self.room.id.clone());
                (p.take, p.relay, p.voice) = (
                    Some(self.takes.get(&item.id).unwrap_or(&item.id).clone()),
                    item.plan().map(str::to_string),
                    None,
                );
                p.sung_at = ctx.now;
                if !item.scoring || item.song.mode == ImportMode::Simple {
                    p.score = None;
                }
                p
            })
            .collect();
        Ok((item.clone(), out))
    }
    /// Scores have been written to the database; update the room.
    pub fn commit_results(
        &mut self,
        id: Option<&str>,
        item: &str,
        list: Vec<Performance>,
        ctx: &Ctx,
        fx: &mut Vec<Effect>,
    ) {
        if self.room.current.as_ref().is_none_or(|c| c.id != item) {
            return;
        }
        for p in list {
            if !self.results.iter().any(|r| r.id == p.id) {
                self.results.push(p);
            }
        }
        match self.room.phase {
            RoomPhase::Result if self.results.iter().all(|p| p.score.is_none()) => {}
            RoomPhase::Result => {
                self.tally();
                self.changed();
                self.broadcast(
                    &ServerMessage::Result { performances: self.results.clone() },
                    false,
                    None,
                )
            }
            RoomPhase::Singing => {
                let native = self.is_local && ctx.native;
                if id.is_none() || (!native && id.is_some_and(|i| self.is_authority(i))) {
                    return self.finish(ctx, fx);
                }
                if native || self.authority().is_some() {
                    return;
                }
                let Some(id) = id else { return };
                self.finished.insert(id.into());
                let waiting = self.expected().into_iter().any(|m| !self.finished.contains(&m));
                if !waiting {
                    self.finish(ctx, fx);
                } else if self.timer.is_none() {
                    self.timer = Some((
                        Timer::Collect,
                        ctx.now + GRACE_MS + self.chain().last().map_or(0.0, |c| c.2),
                    ));
                }
            }
            _ => {}
        }
    }
    /// Whose scores online mode should wait for.
    fn expected(&self) -> Vec<Id> {
        let Some(cur) = &self.room.current else { return vec![] };
        if self.together() {
            return self.singing_now();
        }
        self.room
            .members
            .iter()
            .filter(|m| {
                m.connected
                    && m.kind == ClientKind::Singer
                    && if self.room.mode == RoomMode::Turns {
                        self.involved(&m.id, cur)
                    } else {
                        m.mic
                    }
            })
            .map(|m| m.id.clone())
            .collect()
    }

    /// Called every 100 ms.
    pub fn tick(&mut self, ctx: &Ctx, fx: &mut Vec<Effect>) {
        let now = ctx.now;
        // Offline members
        let gone: Vec<Id> = self
            .conns
            .iter()
            .filter(|(_, c)| c.lost_at.is_some_and(|t| now - t > REMOVE_MEMBER_MS))
            .map(|(i, _)| i.clone())
            .collect();
        let host = self.room.host.clone();
        for g in &gone {
            self.remove_member(g);
        }
        self.elect_host(now);
        if !gone.is_empty() || host != self.room.host {
            self.changed();
        }
        // When the stage playing the audio is gone, the song stays where it is; pause if it takes
        // too long.
        let native = self.is_local && ctx.native;
        if self.room.phase == RoomPhase::Singing
            && self.room.transport.playing
            && self.room.mode == RoomMode::Local
            && !native
            && self.authority().is_none()
        {
            let p = self.room.transport.position_ms;
            let lost = now
                - self
                    .command_at
                    .max(self.conns.values().filter_map(|c| c.lost_at).fold(0.0, f64::max));
            self.anchor(p, now);
            if lost > STAGE_LOST_MS {
                self.room.transport.playing = false;
            }
            if now - self.last_broadcast > 1000.0 || !self.room.transport.playing {
                self.last_broadcast = now;
                self.transport_changed(None);
            }
            return;
        }
        match self.timer {
            Some((t, at)) if now >= at => match t {
                Timer::Start if !self.performer_ready(ctx) => {
                    self.timer = Some((Timer::Start, now + 1000.0))
                }
                Timer::Start => {
                    self.start(now);
                    self.changed();
                }
                Timer::Next => {
                    self.advance(ctx, false);
                    self.changed();
                }
                Timer::Collect => {
                    self.timer = None;
                    self.finish(ctx, fx);
                }
            },
            Some(_) => {}
            None => {
                // Safeguard: move on even if the stage never reports the end.
                if self.room.phase == RoomPhase::Singing
                    && self.room.transport.playing
                    && self.room.transport.loop_ms.is_none()
                    && let Some(c) = &self.room.current
                {
                    let slack = if native || self.authority().is_some() {
                        10_000.0
                    } else {
                        3000.0 + self.chain().last().map_or(0.0, |c| c.2)
                    };
                    if self.position(now) > c.song.duration_ms as f64 + slack {
                        self.finish(ctx, fx);
                    }
                }
            }
        }
    }

    // ---- External changes ----
    pub fn song_updated(&mut self, s: &Song) {
        let mut hit = false;
        for i in self
            .room
            .queue
            .iter_mut()
            .chain(self.room.current.iter_mut())
            .filter(|i| i.song.id == s.id)
        {
            i.song = s.clone();
            hit = true;
        }
        for i in self.undo.iter_mut().flat_map(|u| &mut u.removed).filter(|i| i.song.id == s.id) {
            i.song = s.clone();
        }
        for h in self.history.iter_mut().filter(|h| h.item.song.id == s.id) {
            h.item.song = s.clone();
            hit = true;
        }
        if hit {
            self.show_history();
        }
        if hit {
            self.changed();
        }
    }
    pub fn song_removed(&mut self, id: &str, ctx: &Ctx) {
        let n = self.room.queue.len();
        self.room.queue.retain(|i| i.song.id != id);
        for u in &mut self.undo {
            u.removed.retain(|i| i.song.id != id);
        }
        let current = self.room.current.as_ref().is_some_and(|c| c.song.id == id);
        if current {
            self.advance(ctx, false);
        }
        let h = self.history.len();
        self.history.retain(|h| h.item.song.id != id);
        self.show_history();
        if current || h != self.history.len() || n != self.room.queue.len() {
            self.changed();
        }
    }
    pub fn profile_updated(&mut self, p: &Profile) {
        let mut hit = false;
        let mut set = |x: &mut Option<Profile>| {
            if x.as_ref().is_some_and(|o| o.id == p.id) {
                *x = Some(p.clone());
                hit = true;
            }
        };
        for m in &mut self.room.members {
            set(&mut m.profile);
        }
        for i in self.room.queue.iter_mut().chain(self.room.current.iter_mut()) {
            set(&mut i.requested_by);
            for s in &mut i.singers {
                set(&mut s.profile);
            }
        }
        for m in &self.room.members {
            if m.profile.as_ref().is_some_and(|x| x.id == p.id)
                && let Some(c) = self.conns.get_mut(&m.id)
            {
                c.role = if c.api && p.role == Role::Owner { Role::Member } else { p.role };
            }
        }
        if hit {
            self.changed();
        }
    }
    /// Phone as microphone. Exists only in the room and is not written to the settings.
    pub fn attach_phone(&mut self, member: &str) -> Res<MicConfig> {
        let Some(m) = self.member(member).filter(|m| m.connected) else {
            return err(ErrorCode::NotFound, "member is not connected");
        };
        let (id, name, profile) = (
            format!("phone-{member}"),
            m.profile.as_ref().map(|p| p.name.clone()).unwrap_or_default(),
            m.profile.as_ref().map(|p| p.id.clone()),
        );
        if let Some(x) = self.room.mics.iter().find(|x| x.id == id) {
            return Ok(x.clone());
        }
        let (speaker, muted) = self.phones.get(member).copied().unwrap_or_default();
        // The microphone previously bound to this person is left for others.
        for x in &mut self.room.mics {
            if x.profile_id.is_some() && x.profile_id == profile {
                x.profile_id = None;
            }
        }
        let mic = MicConfig {
            id: id.clone(),
            device_id: PHONE.into(),
            channel: 0,
            label: name,
            gain_db: 0.0,
            fx: FxPreset::default().fx(),
            enabled: !muted,
            profile_id: profile.clone(),
        };
        self.room.mics.push(mic.clone());
        self.room.phone_mics.push(PhoneMicState {
            mic_id: id.clone(),
            member_id: member.into(),
            speaker,
            muted,
            latency_ms: None,
            weak: false,
        });
        // If they are singing, switch to the phone immediately.
        if let Some(mut c) = self.room.current.take() {
            if self.room.shared_mic
                && c.singers.iter().any(|s| {
                    s.member_id.as_deref() == Some(member)
                        || (profile.is_some()
                            && s.profile.as_ref().map(|p| &p.id) == profile.as_ref())
                })
            {
                c.singers.iter_mut().for_each(|s| s.mic_id = Some(id.clone()));
            }
            for s in c.singers.iter_mut().filter(|s| {
                s.member_id.as_deref() == Some(member)
                    || (profile.is_some() && s.profile.as_ref().map(|p| &p.id) == profile.as_ref())
            }) {
                s.mic_id = Some(id.clone());
            }
            // With a single shared microphone and none assigned before, anyone's phone will do.
            if self.room.shared_mic {
                self.assign_mics(&mut c);
            }
            self.room.current = Some(c);
        }
        self.changed();
        Ok(mic)
    }
    pub fn detach_phone(&mut self, member: &str) {
        let id = format!("phone-{member}");
        let n = self.room.mics.len();
        self.room.mics.retain(|m| m.id != id);
        if n == self.room.mics.len() {
            return;
        }
        self.room.phone_mics.retain(|p| p.mic_id != id);
        self.borrowed.remove(&id);
        // Change back to a free physical microphone; if there is none, leave it empty for now.
        for i in &mut self.room.queue {
            for s in &mut i.singers {
                if s.mic_id.as_ref() == Some(&id) {
                    s.mic_id = None;
                }
            }
        }
        if let Some(mut c) = self.room.current.take() {
            for s in &mut c.singers {
                if s.mic_id.as_ref() == Some(&id) {
                    s.mic_id = None;
                }
            }
            self.assign_mics(&mut c);
            self.room.current = Some(c);
        }
        self.changed();
    }
    /// Who can change this phone: the person themselves or the host for the speaker, only the host
    /// for mute.
    pub fn may_set_phone(&self, id: &str, mic: &str, speaker: bool, muted: bool) -> Res<()> {
        let Some(p) = self.room.phone_mics.iter().find(|p| p.mic_id == mic) else {
            return err(ErrorCode::NotFound, "phone microphone not found");
        };
        if self.can_admin(id) || (speaker && !muted && p.member_id == id) {
            Ok(())
        } else {
            err(ErrorCode::Forbidden, "only the host can change this")
        }
    }
    /// Muting keeps the connection and just stops capturing.
    pub fn set_phone(&mut self, mic: &str, speaker: Option<bool>, muted: Option<bool>) {
        let Some(p) = self.room.phone_mics.iter_mut().find(|p| p.mic_id == mic) else { return };
        (p.speaker, p.muted) = (speaker.unwrap_or(p.speaker), muted.unwrap_or(p.muted));
        self.phones.insert(p.member_id.clone(), (p.speaker, p.muted));
        let on = !p.muted;
        if let Some(m) = self.room.mics.iter_mut().find(|m| m.id == mic) {
            m.enabled = on;
        }
        self.changed();
    }
    pub fn report_phone(&mut self, member: &str, latency_ms: f32, weak: bool) {
        let Some(p) = self.room.phone_mics.iter_mut().find(|p| p.member_id == member) else {
            return;
        };
        let ms = Some(latency_ms).filter(|x| x.is_finite()).map(|x| x.clamp(0.0, 10_000.0));
        if (p.latency_ms, p.weak) == (ms, weak) {
            return;
        }
        (p.latency_ms, p.weak) = (ms, weak);
        self.changed();
    }
    /// Find the currently connected person by reconnect key.
    pub fn by_client(&self, resume: &str) -> Option<&Member> {
        let id = self
            .conns
            .iter()
            .find(|(_, c)| c.lost_at.is_none() && c.resume.as_deref() == Some(resume))?
            .0;
        self.member(id)
    }
    /// Sync the microphone list after settings change, keeping the current assignments.
    pub fn sync_mics(&mut self, mics: &[MicConfig]) {
        let phones: Vec<MicConfig> =
            self.room.mics.iter().filter(|m| m.device_id == PHONE).cloned().collect();
        let mut new: Vec<MicConfig> = mics
            .iter()
            .filter(|m| m.device_id != PHONE)
            .map(|m| {
                let mut m = m.clone();
                if let (Some(b), Some(o)) =
                    (self.borrowed.get_mut(&m.id), self.room.mics.iter().find(|o| o.id == m.id))
                {
                    b.base = std::mem::replace(&mut m.fx, o.fx.clone());
                }
                if m.profile_id.is_none() {
                    m.profile_id = self
                        .room
                        .mics
                        .iter()
                        .find(|o| o.id == m.id)
                        .and_then(|o| o.profile_id.clone());
                }
                m
            })
            .collect();
        new.extend(phones);
        self.borrowed.retain(|id, _| new.iter().any(|m| &m.id == id));
        if new != self.room.mics {
            self.room.mics = new;
            self.changed();
        }
    }
    /// The room closes.
    pub fn close_all(&self) {
        for c in self.live() {
            c.out.dismiss(ApiError::new(ErrorCode::RoomClosed, "the room was closed"));
        }
    }
    pub fn may_close(&self, id: &str) -> bool {
        !self.is_local && self.can_admin(id)
    }
}
