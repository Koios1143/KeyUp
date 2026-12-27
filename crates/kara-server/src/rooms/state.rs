//! 房間規則。這裡沒有 I/O：輸入動作與現在時間，改變狀態並把訊息放進各連線的佇列。
mod together;
use super::outbox::{Outbox, encode};
use crate::util::{new_id, random_below};
use kara_core::*;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};

pub const MAX_QUEUE: usize = 500;
/// 手機麥克風的裝置代號。
pub const PHONE: &str = "external";
const MAX_HISTORY: usize = 200;
/// 房間狀態每次變更都會廣播，只帶最近幾首；完整的從 `GET /rooms/{code}` 取得。
const HISTORY_SENT: usize = 30;
const UNDO_STEPS: usize = 20;
/// 復原用：操作前的順序，與這次操作拿掉的項目。
struct Undo {
    by: Id,
    at: f64,
    order: Vec<Id>,
    removed: Vec<QueueItem>,
    pinned: HashSet<Id>,
}
/// 每個人每秒最多送幾個反應，與一次可以連送幾個。
const REACTIONS_PER_S: f64 = 8.0;
const REACTION_BURST: f64 = 12.0;
pub const MAX_MEMBERS: usize = 200;
/// 其中訪客最多這麼多人，成員一定還有位置。
const MAX_GUESTS: usize = 160;
/// 指令下達後，舞台回報的舊位置在這段時間內不採用。
const SETTLE_MS: f64 = 1500.0;
/// 開始播放到第一句至少隔這麼久。前奏太短的歌先等一下再出聲，讓人來得及準備。
const LEAD_MS: f64 = 4000.0;
/// 線上模式等其他人交成績的時間。
const GRACE_MS: f64 = 6000.0;
/// 提早結束的歌等成績多久。引擎沒有回應時才會等到這麼久。
const CUT_MS: f64 = 10_000.0;
/// 唱到第一句之後這麼久，提早結束也算唱過。不知道第一句在哪裡時，從頭算起。
const SUNG_MS: f64 = 2000.0;
const REMOVE_MEMBER_MS: f64 = 120_000.0;
const HOST_HANDOVER_MS: f64 = 15_000.0;
/// 被移出的人多久不能再加入。
const BLOCK_MS: f64 = 300_000.0;
const STAGE_LOST_MS: f64 = 60_000.0;
/// 定時器停了這麼久，就是電腦睡眠過：醒來不能把這段時間當成唱過了。
const SLEPT_MS: f64 = 20_000.0;
/// 系統時間與實際經過的時間差這麼多，就是時鐘被校正過。
const CLOCK_STEP_MS: f64 = 2000.0;
/// 沒有回報延遲時，合唱接力每一棒的預設延遲。
pub const DEFAULT_CHAIN_MS: f64 = 120.0;

const SUNG: &str = "the song has started, lines can be divided again before the next one";
/// 每個人的聲部。
fn parts(l: &[SingerSlot]) -> Vec<Part> {
    let mut v: Vec<Part> = l.iter().map(|s| s.part).collect();
    v.sort();
    v
}
/// 演唱者、接力或歌詞改變後，讓分配與錄音跟著一致。`may_divide` 是還沒開始唱：開始之後句子維持原樣。
/// 線上房間的每個人都用自己的裝置播放。`Local` 只有主持人那台會播放伴奏，其他人都聽不到，所以改成一起唱；`Together` 反過來只用在線上。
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
        // 每個人要有自己的聲部。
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
/// 誰會被錄音。接力一開始就看得到，所以預設錄每個人；一起唱時只錄自己同意的人。退出的人換下來再換回去還是不錄。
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

/// 點一次的歌不留紀錄，也就沒有地方放錄音；除非要留在曲庫。
fn keeps(i: &QueueItem, party: &PartySettings) -> bool {
    !i.song.temporary || i.keep || party.keep_requests
}

pub type Res<T> = Result<T, ApiError>;
fn err<T>(code: ErrorCode, m: &str) -> Res<T> {
    Err(ApiError::new(code, m))
}

/// 規則需要、但要先從資料庫或歌曲包讀的資料。沒有列出的就是不需要或讀不到。
#[derive(Debug, Clone, Default)]
pub struct Notes {
    /** 以歌曲編號查詢，用來分配接力 */
    pub outlines: HashMap<Id, Outline>,
    /** 演唱設定裡開著「儲存錄音」的人 */
    pub agreed: HashSet<Id>,
    /** 不在資料庫裡的人：沒有登入的臨時訪客，或已刪除的帳號。沒有人能管理他的錄音，所以不錄 */
    pub unknown: HashSet<Id>,
}
/// 規則需要的設定與環境，每次呼叫時傳入，設定改了立即生效。
#[derive(Clone)]
pub struct Ctx {
    pub now: f64,
    pub party: PartySettings,
    pub native: bool,
    /** 主機開啟評分 */
    pub scoring: bool,
    /** 主機開啟錄音 */
    pub recording: bool,
    pub notes: Arc<Notes>,
    pub voices: Arc<Voices>,
    /** 本機房間的防嘯叫設定 */
    pub feedback_guard: Option<bool>,
    /** 本機房間所有人共用一支麥克風 */
    pub shared_mic: bool,
}
/// 每個人自己的麥克風效果（`SingerPrefs.fx`）與待唱上限，所有房間共用。`dirty` 是還沒寫進資料庫的人。
#[derive(Default)]
pub struct Voices(Mutex<(HashMap<Id, VoiceFx>, HashSet<Id>)>, Mutex<HashMap<Id, u32>>);
impl Voices {
    /// 房主替這個帳號設定的待唱上限，0 是不限。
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
    /// 與資料庫一致的值。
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
    /// 唱歌時調整的值，稍後存檔。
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
/// 某支麥克風正套用歌手自己的效果；唱完還原成 `base`。
struct Borrowed {
    by: Id,
    applied: VoiceFx,
    base: VoiceFx,
}

pub struct Conn {
    pub out: Arc<Outbox>,
    /// 每次重連加 1，舊連線結束時不會誤把新連線標成離線。
    pub epoch: u64,
    /// 用戶端自選重連碼的雜湊。
    pub resume: Option<String>,
    pub role: Role,
    /// 以 API 憑證連線：權限不會超過成員。
    api: bool,
    /// 沒有登入時的來源位址，用來計算點歌數量。
    from: Option<String>,
    /// 從別的裝置遙控；主機關閉手機遙控時斷線。
    phone: bool,
    joined: u64,
    lost_at: Option<f64>,
    /// 還能送幾個反應，與上次計算的時間。
    reactions: (f64, f64),
}
/// 個人偏好，換歌時套用。
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ItemPrefs {
    pub guide: Option<f32>,
    pub fill_in: Option<bool>,
    /// 有人自己決定過要不要錄音，之後換人也不改回預設。
    pub record_set: bool,
    /// 這首歌裡退出錄音的人，換下來再換回去也一樣。
    pub refused: HashSet<Id>,
    /// 這首歌裡同意錄音的人，不論個人設定。
    pub accepted: HashSet<Id>,
}
/// 在舞台上親手調過的導唱音量與補唱。`was` 是當時的個人設定，之後改了個人設定就以設定為準。
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Tuned {
    was: (Option<f32>, Option<bool>),
    now: (f32, bool),
}
/// 最多記住幾組歌手的調整。
const MAX_TUNED: usize = 200;
/// 拿掉還在準備的歌之後，這段時間內可以復原；過了就停止準備。
const UNDO_PREPARING_MS: f64 = 60_000.0;
/// 這首歌是誰在唱；沒有登入的人不分。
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
    /// 最後一次親手調的導唱音量與補唱。`StageTuning::Stage` 時所有人都用這個值。
    pub tuned: Option<(f32, bool)>,
    /// 每個人（或每組人）唱歌時調過的值。`StageTuning::Person` 時只用在他們自己的歌。
    pub tuned_by: HashMap<String, Tuned>,
    /// 有人親手排過位置的歌（插播、拖曳）。切換點歌順序時留在原位。
    pub pinned: HashSet<Id>,
    /// 目前清單採用的規則；剛啟動時還不知道。
    fair: Option<bool>,
    counter: u64,
    timer: Option<(Timer, f64)>,
    /// 使用者在準備階段按了暫停，等他按播放。
    hold: bool,
    command_at: f64,
    /// 目前這首歌第一句的時間；引擎載入譜面後才知道。
    sings_at: Option<(Id, f64)>,
    finished: HashSet<Id>,
    pub results: Vec<Performance>,
    last: Option<QueueItem>,
    /// 目前與上一首的這一次演唱。重唱是新的一次，錄音才不會疊在一起。
    takes: HashMap<Id, Id>,
    last_broadcast: f64,
    borrowed: HashMap<String, Borrowed>,
    /// 麥克風本身的效果或音量改過，還沒寫進設定檔。
    pub mics_dirty: bool,
    pub history: Vec<HistoryItem>,
    undo: Vec<Undo>,
    /// 目前這首唱到最後，不是被切掉。
    sung: bool,
    /// 提早結束，正在等引擎交出成績和錄音。
    cut: bool,
    /// 引擎載入失敗，不會有成績。
    broken: bool,
    /// 按了立即播放的歌：前一首的成績看完就開始，不倒數。
    rush: Option<Id>,
    /// 被移出的人：帳號編號或重連碼雜湊，與到期時間。
    blocked: Vec<(String, f64)>,
    /// 沒有登入的人點的歌：成員編號與來源位址。
    origins: HashMap<Id, (Id, String)>,
    /// 準備失敗的匯入工作。位置還留著，但是不占點歌的人的名額。
    stuck: HashSet<Id>,
    /// 換掉的房號。原本就在裡面的人斷線後，仍能以舊房號接回來。
    pub old_codes: Vec<String>,
    /// 每個人的手機麥克風設定 (喇叭, 靜音)，手機重新接上時沿用。
    phones: HashMap<Id, (bool, bool)>,
    /// 主畫面離線當時的連線序號：之後才加入的舞台可以立刻接手，原本就在的要等一下。
    main_left: u64,
    /// 主畫面重新連上的時間。聲音可能一直沒停，所以它回報的第一個位置優先。
    main_back: Option<f64>,
    /// `Together`：這首歌以前的總分，還沒加上這一首。
    pub before: Vec<Standing>,
    /// `Together`：已經查過誰同意錄音的那份名單：項目編號與每個人。
    asked: Option<(Id, Vec<Id>)>,
    /// `Together`：看完成績、回到等待室的人。
    back: HashSet<Id>,
}
/// 兩次定時器之間的時鐘異常：系統時間多走或少走了多少，與電腦是不是睡過。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gap {
    pub shift: f64,
    pub slept: bool,
}
/// `wall` 是系統時間的差，`real` 是單調時鐘的差；有的平台睡眠時單調時鐘不走，所以兩個都看。
pub fn clock_gap(wall: f64, real: f64) -> Option<Gap> {
    if wall.max(real) > SLEPT_MS {
        return Some(Gap { shift: wall, slept: true });
    }
    ((wall - real).abs() > CLOCK_STEP_MS).then_some(Gap { shift: wall - real, slept: false })
}
/// 需要在鎖外執行的事。
#[derive(Debug, PartialEq)]
pub enum Effect {
    Played(Id),
    /** 一起唱的名單變了，要查誰同意錄音 */
    Cast,
}

pub struct Join {
    pub kind: ClientKind,
    pub profile: Option<Profile>,
    pub role: Role,
    pub api: bool,
    pub from: Option<String>,
    /** 從別的裝置遙控 */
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

    // ---- 送訊息 ----
    /// 派對規則與防嘯叫跟著設定更新，讓畫面知道哪些操作可用。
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
    /// 引擎開始或停止壓制某支麥克風的嘯叫。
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
        // 麥克風拿掉後，壓制嘯叫的標示也跟著消失。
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
        // 舞台回報位置（except 有值）不需要存檔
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

    // ---- 成員 ----
    pub fn member(&self, id: &str) -> Option<&Member> {
        self.room.members.iter().find(|m| m.id == id)
    }
    fn member_mut(&mut self, id: &str) -> Option<&mut Member> {
        self.room.members.iter_mut().find(|m| m.id == id)
    }
    pub fn connected(&self) -> usize {
        self.live().count()
    }

    /// 加入或重連。回傳 (成員 id, 連線序號)。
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
        // 同一個重連碼換了帳號或登出：當成另一個人，舊的身分、主持權與麥克風都不沿用。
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
        // 沒有重連碼時，同一帳號、同類型且已離線的成員視為同一人。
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
                    // 離開期間有人跳轉或暫停時以指令為準，剛回來時回報的舊位置不採用。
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
    /// 舞台與擁有者一定進得來；成員不會被訪客擠掉。額滿時先讓出已經離線的訪客的位置。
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
            // 舞台重新整理網頁時，歌曲停在原處等它回來。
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
    /// 本機房間的 host 就是負責播放聲音的舞台；線上房間的 host 是主持人。
    fn elect_host(&mut self, now: f64) {
        let ok = |s: &Self, id: &str| {
            s.conns.get(id).is_some_and(|c| c.lost_at.is_none_or(|t| now - t < HOST_HANDOVER_MS))
        };
        // 主畫面重新整理時等它回來，聲音才不會跑到別的畫面。這時才打開的舞台例外：多半就是換一個分頁重開。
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
            // 房主本人連進來時把主持權還給他。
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
    /// Chain 模式每人伴奏要晚多少：前面每一棒延遲的總和。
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

    // ---- 權限 ----
    fn role(&self, id: &str) -> Role {
        self.conns.get(id).map_or(Role::Guest, |c| c.role)
    }
    /// 成員以上、舞台、線上房間的主持人。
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
    /// 不受派對規則限制的人：房主、主機上沒有登入的畫面、線上房間的主持人。
    /// 成員也能在自己的裝置打開舞台，所以登入成員的舞台照成員的權限。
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
    /// 別人的歌依派對規則；自己點的或自己唱的一律可以。
    fn need_item(&self, id: &str, item: &QueueItem, level: PartyLevel) -> Res<()> {
        if self.involved(id, item) { Ok(()) } else { self.need(id, level, "not your item") }
    }
    /// 改變正在唱的歌聽起來的樣子。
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
    /// 不在這個房間裡的人請它暫停，例如自己進了線上房間而主機還在播歌。規則和在房間裡一樣；`here` 是主機上的畫面。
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
    /// 會打斷正在唱的人的動作。
    fn need_disrupt(&self, id: &str, ctx: &Ctx) -> Res<()> {
        if self.room.current.as_ref().is_some_and(|i| self.involved(id, i)) {
            Ok(())
        } else {
            self.need(id, ctx.party.can_skip, "you cannot skip or seek")
        }
    }

    // ---- 時鐘 ----
    pub fn position(&self, now: f64) -> f64 {
        self.room.transport.position_at(now)
    }
    fn anchor(&mut self, position: f64, now: f64) {
        let max = self.room.current.as_ref().map_or(0.0, |c| c.song.duration_ms as f64) + 30_000.0;
        self.room.transport.position_ms =
            position.clamp(-LEAD_MS * self.room.transport.rate as f64, max);
        self.room.transport.at = now;
    }
    /// 引擎載入了譜面。沒有歌詞也沒有音的歌不用等。
    pub fn set_sings_at(&mut self, item: &str, chart: Option<&Chart>) {
        let first = chart.and_then(|c| {
            c.lines
                .iter()
                .map(|l| l.start_ms)
                .min()
                .or_else(|| c.notes.iter().map(|n| n.start_ms).min())
                .map(|t| t as f64 + c.offset_ms as f64)
        });
        self.sings_at = first.map(|t| (item.into(), t));
    }
    /// 從頭開始時要先等多久，以歌曲的毫秒計。這段時間位置是負的，歌詞和音高照樣前進，到 0 才出聲。
    fn lead(&self) -> f64 {
        let first = self.sings_at.as_ref().filter(|(i, _)| self.is_current(i)).map(|x| x.1);
        first.map_or(0.0, |t| (LEAD_MS * self.room.transport.rate as f64 - t.max(0.0)).max(0.0))
    }
    /// 聲音由誰播放：本機模式是 host 舞台；線上模式各播各的，以伺服器時鐘為準。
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

    // ---- 流程 Idle → Ready → Singing → Result → 下一首 ----
    fn arm_start(&mut self, now: f64) {
        // 一起唱要等每個人按準備，見 `together`。
        if self.together() {
            return;
        }
        let s = self.room.party.start_countdown_s;
        if s > 0 && self.room.phase == RoomPhase::Ready && !self.hold && self.timer.is_none() {
            self.timer = Some((Timer::Start, now + s as f64 * 1000.0));
        }
    }
    /// 換到下一首。沒有歌時回到 Idle。
    fn advance(&mut self, ctx: &Ctx, force: bool) {
        if let Some(c) = &self.room.current {
            // 一次性點歌的成績不存檔，所以沒有編號可查。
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
        // 還在準備的歌留在原來的位置，先唱後面的。
        let Some(at) = self.room.queue.iter().position(|i| i.job_id.is_none()) else { return };
        let mut item = self.room.queue.remove(at);
        item.scoring &= ctx.scoring;
        for u in &mut self.undo {
            u.order.retain(|x| *x != item.id);
        }
        // 導唱音量與補唱：整個舞台共用時沿用最後調的值；否則用這個人自己的，不沿用上一位的。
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
    /// 點歌的人在個人設定裡的導唱音量與補唱。
    fn wishes(&self, item: &str) -> (Option<f32>, Option<bool>) {
        self.prefs.get(item).map_or((None, None), |p| (p.guide, p.fill_in))
    }
    /// 有人親手調了導唱音量或補唱：下次輪到同樣的人，或整個舞台共用時的下一首，都照這樣。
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
    /// 伺服器重新啟動：目前歌曲從頭開始，等使用者按播放。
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
    /// 這首歌最後一次在這個房間出現的時間；還在清單上或能復原時是現在。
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
    /// 這個人點了這首，而且正在唱或在清單裡。
    pub fn requested(&self, song: &str, who: &str) -> bool {
        self.room
            .queue
            .iter()
            .chain(&self.room.current)
            .any(|i| i.song.id == song && i.requested_by.as_ref().is_some_and(|p| p.id == who))
    }
    /// 正在播放，或在待唱清單裡。
    pub fn uses(&self, song: &str) -> bool {
        self.room.queue.iter().chain(&self.room.current).any(|i| i.song.id == song)
    }
    /// 包含完整演唱紀錄的房間狀態。
    pub fn full(&self) -> Room {
        Room { history: self.history.clone(), ..self.room.clone() }
    }
    /// 沒指定麥克風的歌手：先用綁定給他的，再依序分配空的。共用一支時所有人都用同一支。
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
        // 麥克風傳來傳去時，固定給某人的那支在他沒唱的歌也要能用；手機只屬於本人。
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
        // 接力時麥克風不夠就傳著唱，照句子分得出是誰。手機只給本人。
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
    /// 提早結束：跳到歌曲結尾，之後和唱完一樣，由引擎交出到這裡為止的成績和錄音。
    /// 還沒開始唱、沒有人能交成績，或已經在等的時候再按一次，傳回 false，直接換下一首。
    fn cut_short(&mut self, ctx: &Ctx) -> bool {
        let Some(c) = self
            .room
            .current
            .as_ref()
            .filter(|_| self.room.phase == RoomPhase::Singing && !self.cut && !self.broken)
        else {
            return false;
        };
        let first =
            self.sings_at.as_ref().filter(|(i, _)| *i == c.id).map_or(0.0, |x| x.1.max(0.0));
        let (now, end) = (ctx.now, c.song.duration_ms as f64);
        let singer = if self.room.mode == RoomMode::Local {
            self.authority().is_some() || (self.is_local && ctx.native)
        } else {
            !self.expected().is_empty()
        };
        if !singer || self.position(now) < first + SUNG_MS {
            return false;
        }
        self.anchor(end, now);
        let t = &mut self.room.transport;
        (t.playing, t.loop_ms) = (true, None);
        self.command_at = now;
        self.cut = true;
        self.timer = Some((Timer::Collect, now + CUT_MS));
        true
    }
    /// 演唱結束。沒有成績就直接換下一首。
    fn finish(&mut self, ctx: &Ctx, fx: &mut Vec<Effect>) {
        let Some(cur) = &self.room.current else { return };
        if !self.cut {
            fx.push(Effect::Played(cur.song.id.clone()));
        }
        self.sung = !self.cut;
        let p = self.position(ctx.now);
        self.anchor(p, ctx.now);
        self.room.transport.playing = false;
        // 不評分的歌沒有成績畫面。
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

    // ---- 點歌 ----
    /// 公平輪替：每人的第 n 首排在所有人的第 n 首之後、第 n+1 首之前。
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
    /// 切換「輪流」與「照點歌順序」時，把等待中的歌重新排好。親手排過位置的留在原來的第幾首，其他的依規則填滿空位：
    /// 輪流時每次取目前輪到最少次的人最早點的一首，和 `fair_index` 逐首加入的結果相同；否則依點歌時間。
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
    /// `by` 是點歌的成員。匯入完成時他可能已經離開，這時由 `trusted` 決定是否受訪客的限制。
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
    /// 整張歌單，一次更新。能加幾首就加幾首；一首都加不進去才算錯誤。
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
    /// 這個人現在能不能再點一首。`waiting` 是他還在匯入、之後會自動點的歌。
    /// 上限對成員與訪客都有效；房主、主機的畫面、線上房間的主持人不受限。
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
        // 能暫停點歌的人自己不受影響，但是訪客一律要等，否則開放給所有人時等於沒有作用。
        if self.room.queue_locked
            && (ctx.party.can_lock == PartyLevel::Owner
                || !(account || by.is_some_and(|b| self.can_manage(b))))
        {
            return err(ErrorCode::QueueLocked, "queue is locked");
        }
        let who = profile.map_or("", |p| p.id.as_str());
        // 沒有登入的人可以隨意換名字，所以同一條連線、同一個位址點的都算。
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
    /// 能不能把唱過的歌留在曲庫：主機的畫面，或能匯入到曲庫的人。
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
    /// 目前在房間裡、而且能點歌的某個人。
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
        // 點歌時已經選好幾個人：沒有接力就是要一起唱，不套用房間的預設。
        let mode = if item.singers.len() > 1 { RoomMode::Local } else { self.room.mode };
        let mut prefs = prefs;
        // 點歌時就打開錄音，和之後才打開是同一件事。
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
    // ---- 還在準備的歌 ----
    /// 這個位置還要不要：在清單裡，或剛拿掉、還能復原。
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
    /// 佔著位置的歌：(清單項目, 匯入工作)。
    pub fn preparing(&self) -> Vec<(Id, Id)> {
        self.room
            .queue
            .iter()
            .chain(self.undo.iter().flat_map(|u| &u.removed))
            .filter_map(|i| Some((i.id.clone(), i.job_id.clone()?)))
            .collect()
    }
    /// 沒有要準備了：位置一起拿掉，也不能復原。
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
    /// 準備到一半知道了更多（歌名、長度、封面），或失敗、重試。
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
            // 工作不知道長度與來源時，保留點歌當下寫的。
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
    /// 可以唱了：歌放進原本的位置。點歌之後改過的調、歌手等都留著。位置已經不在時回 false。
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
    /// 記下目前的清單，之後可以復原。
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
    /// 個人偏好留到不可能再復原為止。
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
        // 之後才點的歌接在後面；已經唱掉的不會回來。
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

    // ---- 指令 ----
    /// 只觀看的人（包含唯讀憑證）能做的事。所有指令執行前都要先經過這裡。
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
    /// 剛被請出去的人，還在匯入的歌不要再加進來。
    pub fn is_blocked(&self, profile: &str, now: f64) -> bool {
        self.blocked.iter().any(|b| b.0 == profile && b.1 > now)
    }
    /// 換房號。裡面的人不受影響，會從房間狀態得到新的房號。
    pub fn set_code(&mut self, code: String) {
        self.old_codes.push(std::mem::replace(&mut self.room.code, code));
        if self.old_codes.len() > 5 {
            self.old_codes.remove(0);
        }
        self.changed();
    }
    /// 剛才還在這裡的人帶著現在或以前的房號接回來：要有同一個重連碼與同一個帳號。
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
    /// 關閉以 API 憑證連線的人。
    /// 主機關閉手機遙控。正在唱的歌不受影響，唱完才斷線。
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
    /// 處理不需要資料庫的訊息。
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
                // 按播放可能是跳過別人的成績，或替別人開始。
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
                // 唱的時候歌詞改過，再唱一次才照新的句子分配。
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
                // 會切掉別人正在唱的歌或成績畫面，要有切歌權限。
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
                // 其他分法一律重新算，隨機每次都不同；改成自己分配時從現在的分法開始。
                let old = item.relay.take().map(|r| r.plan).unwrap_or_default();
                item.relay = relay.map(|r| Relay {
                    plan: match r.order {
                        RelayOrder::Custom if r.plan.is_empty() => old,
                        RelayOrder::Custom => r.plan,
                        _ => String::new(),
                    },
                    order: r.order,
                });
                // 這裡的 null 是真的要一起唱，不套用房間的預設。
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
                    // 打開的人同意錄自己，也能替他可以決定的人同意。接力裡退出的人不受影響。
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
                // 任何人都能替別人退出，改回要錄只有本人可以。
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
                // 唱到一半加入的人也要有麥克風，否則沒有音高與成績。
                if recast && let Some(mut c) = self.room.current.take() {
                    self.assign_mics(&mut c);
                    self.room.current = Some(c);
                }
                self.changed();
            }
            // 本機房間由 `handle_command` 寫進設定，再同步回來。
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
                // 從現在的位置接著唱；原本的主畫面不在時，歌曲停在它離開的地方。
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
                // 順序決定誰在通話裡、接力排第幾：演唱者只能在沒有歌的時候改自己的，快開始時也不行。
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
                    // 排到指定位置，其他人依序遞補，順序永遠連續不重複。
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
                // 本機房間只有這台的舞台或擁有者能請人離開。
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
                // 訪客只能拿空的麥克風給自己，或放掉自己的。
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
                        // 手機只屬於本人；自己有麥克風時用自己的，由下面重新分配。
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
                    // 歌手調的是自己的效果，記在個人設定；別人幫忙調的只到這首歌結束。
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
                // 只收代號，不能把文字送上舞台。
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
    /// 麥克風目前的使用者，或能管理房間的人。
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
    /// 讓麥克風效果符合目前的歌手：準備與演唱中用歌手自己的，唱完還原。每次動作後呼叫。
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
    /// 麥克風本身的設定，不含歌手暫時套用的效果。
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
    /// 成績的 `take` 是哪個項目，包含剛唱完的。`take` 是項目編號加上這一次的編號；舊的成績只有項目編號。
    pub fn sung_item(&self, take: &str) -> Option<&QueueItem> {
        self.room.current.iter().chain(&self.last).chain(self.history.iter().map(|h| &h.item)).find(
            |i| {
                take.strip_prefix(i.id.as_str()).is_some_and(|r| r.is_empty() || r.starts_with('-'))
            },
        )
    }
    /// 房主允許，而且正在準備或演唱的人沒有關掉。
    fn takes_reactions(&self, ctx: &Ctx) -> bool {
        let sung = matches!(self.room.phase, RoomPhase::Ready | RoomPhase::Singing);
        ctx.party.reactions != ReactionLevel::Off
            && !(sung && self.room.current.as_ref().is_some_and(|c| !c.reactions))
    }
    /// 送得太快的反應不採用。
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
    /// 能不能替這個人同意錄音：只有本人可以。沒有拿著手機的人用主機的畫面。`web/src/app/queue/queue.ts` 的 `mayRecord` 是同一套規則。
    fn speaks_for(&self, member: &str, who: &str) -> bool {
        let Some(m) = self.member(member) else { return false };
        let is = |m: &Member| m.profile.as_ref().is_some_and(|p| p.id == who);
        is(m)
            || (self.is_local
                && m.kind == ClientKind::Stage
                && !self.room.members.iter().any(|x| x.connected && x.id != member && is(x)))
    }
    /// 這個人關掉「儲存錄音」：已經點的歌也不再錄他，正在唱的連同已經錄到的一起丟掉。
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
    /// 開始唱以後不能重新分配句子，否則已經算過的分數對不起來。
    fn may_divide(&self, item: &str) -> Res<()> {
        if self.is_current(item) && !matches!(self.room.phase, RoomPhase::Ready) {
            err(ErrorCode::Conflict, SUNG)
        } else {
            Ok(())
        }
    }
    /// 有接力、而且可能要重新分配的歌。
    pub fn relays(&self, song: &str) -> bool {
        self.room
            .current
            .iter()
            .chain(&self.room.queue)
            .any(|i| i.song.id == song && i.relay.is_some())
    }
    /// 歌詞改了。句數相同時沿用原本的分配；正在唱的歌維持原樣。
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

    /// 舞台回報真實位置。`playing=false` 代表還在載入或緩衝：只修正位置，不改變使用者的播放意圖。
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
        // 還沒出聲，引擎停在開頭等。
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

    /// 音訊裝置拔掉時暫停在原處。
    pub fn pause_for_device(&mut self, now: f64) {
        if self.room.phase != RoomPhase::Singing || !self.room.transport.playing {
            return;
        }
        let p = self.position(now);
        self.anchor(p, now);
        self.room.transport.playing = false;
        self.transport_changed(None);
    }
    /// 這首歌載入失敗：停在原處等人處理，不自動開始也不自動跳過，免得整個清單被跑完。按播放會再試一次。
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
    /// 睡眠或校正時間之後：歌曲留在原來的位置，各種期限跟著平移。睡過的話先暫停，喇叭才不會突然出聲。
    pub fn resync(&mut self, last: f64, now: f64, gap: Gap) {
        let t = &self.room.transport;
        // 醒來後舞台可能已經先回報過位置。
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
    /// 有人回頭再唱或暫停：不再等著收成績結束這首歌。
    fn stop_collecting(&mut self) {
        if matches!(self.timer, Some((Timer::Collect, _))) {
            self.timer = None;
        }
        (self.cut, self.rush) = (false, None);
    }

    // ---- 成績 ----
    /// 檢查並補齊用戶端送來的成績。回傳所屬的歌曲項目與整理後的成績。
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
        // 換歌後才送到的成績，歸給上一首。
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
        // 一起唱時每個人有自己的 Key，沒有上場的人不能交成績。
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
                // 舞台只能記在這首歌的歌手名下，其他人只能記在自己名下。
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
    /// 成績已寫入資料庫，更新房間。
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
    /// 線上模式要等誰的成績。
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

    /// 每 100 ms 呼叫一次。
    pub fn tick(&mut self, ctx: &Ctx, fx: &mut Vec<Effect>) {
        let now = ctx.now;
        // 離線成員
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
        // 播放聲音的舞台不在時，歌曲停在原處；太久就暫停。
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
                // 保險：舞台沒有回報結束時也要能往下走。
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

    // ---- 外部變更 ----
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
    /// 手機當麥克風。只存在於房間，不寫進設定。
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
        // 這個人原本綁定的麥克風留給別人。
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
        // 正在唱的話立刻改用手機。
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
            // 共用一支而且原本沒有麥克風時，誰的手機都可以。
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
        // 改回空的實體麥克風，沒有就先空著。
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
    /// 誰能改這支手機：喇叭是本人或主持人，靜音只有主持人。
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
    /// 靜音時保留連線，只是不收音。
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
    /// 以重連碼找出目前連線中的人。
    pub fn by_client(&self, resume: &str) -> Option<&Member> {
        let id = self
            .conns
            .iter()
            .find(|(_, c)| c.lost_at.is_none() && c.resume.as_deref() == Some(resume))?
            .0;
        self.member(id)
    }
    /// 設定改變後同步麥克風清單，保留目前的指定對象。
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
    /// 房間關閉。
    pub fn close_all(&self) {
        for c in self.live() {
            c.out.dismiss(ApiError::new(ErrorCode::RoomClosed, "the room was closed"));
        }
    }
    pub fn may_close(&self, id: &str) -> bool {
        !self.is_local && self.can_admin(id)
    }
}
