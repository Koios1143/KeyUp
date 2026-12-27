//! 房間狀態與 WebSocket 訊息。伺服器是唯一的狀態來源：
//! 任何裝置送出 `ClientMessage`，伺服器套用後廣播 `ServerMessage`。

use crate::{
    ApiError, Backgrounds, Badge, GuideVoice, IceServer, Id, ImportJob, LiveScore, MicConfig, Part,
    PartySettings, Performance, PitchFrame, Profile, Song, UnixMs, VoiceFx,
};

model! {
    pub enum ClientKind {
        /** 播放影片與聲音的主畫面 */
        Stage,
        /** 手機遙控 */
        Remote,
        /** 線上參加者，自己播放並演唱 */
        Singer,
        /** 只看 */
        Viewer,
    }
}
model! {
    #[derive(Default)]
    pub enum RoomMode {
        #[default]
        Local,
        /** 線上房間的預設：每個人同時唱同一首、各自評分。演唱的人聽不到彼此，只有旁觀的人聽得到 */
        Together,
        /** 一人一首 */
        Turns,
        /** 一人一句 */
        Split,
        /** 領唱在前、其餘依序延遲的合唱 */
        Chain,
    }
}
model! {
    pub struct Mix {
        pub instrumental: f32,
        pub lead: f32,
        pub backing: f32,
        pub mic: f32,
    }
}
impl Default for Mix {
    fn default() -> Self {
        Self { instrumental: 0.9, lead: 0.0, backing: 0.5, mic: 1.0 }
    }
}
model! {
    /// 位置推算：playing 時目前位置 = position_ms + (伺服器現在時間 - at) × rate。
    pub struct Transport {
        pub playing: bool,
        pub position_ms: f64,
        pub at: UnixMs,
        pub rate: f32,
        /// 半音，-12..=12。
        pub key: i8,
        pub mix: Mix,
        pub loop_ms: Option<(f64, f64)>,
        /// 停止演唱時由原唱補上。
        pub fill_in: bool,
        /// 導唱只播這個人的聲音（音量仍是 `mix.lead`），和聲不播。null 是全部。只有 `song.stems` 有 `male` 與 `female` 的歌有作用，換歌時還原。
        #[serde(default)]
        pub guide_voice: Option<GuideVoice>,
    }
}
impl Default for Transport {
    fn default() -> Self {
        Self {
            playing: false,
            position_ms: 0.0,
            at: 0.0,
            rate: 1.0,
            key: 0,
            mix: Mix::default(),
            loop_ms: None,
            fill_in: false,
            guide_voice: None,
        }
    }
}
model! {
    pub struct SingerSlot {
        pub part: Part,
        pub profile: Option<Profile>,
        pub mic_id: Option<String>,
        pub member_id: Option<Id>,
    }
}
model! {
    #[derive(Default)]
    pub enum RelayOrder {
        /** 每句換人 */
        #[default]
        Line,
        /** 每段換人 */
        Section,
        Random,
        /** 自己分配 */
        Custom,
    }
}
model! {
    /// 接力。`plan` 一句一個字，順序和 `Chart.lines` 相同：`a`–`h` 是那個聲部的人唱，`*` 是一起唱。
    /// 由伺服器填寫；只有 `Custom` 採用用戶端送來的內容。長度和歌詞不同時當作沒有接力。
    #[derive(Default)]
    pub struct Relay {
        pub order: RelayOrder,
        #[serde(default)]
        pub plan: String,
    }
}
model! {
    pub struct QueueItem {
        pub id: Id,
        pub song: Song,
        /// 還在準備，值是匯入工作的編號；可以唱時為 null。輪到時先唱後面已經準備好的歌。
        /// 歌還沒下載完時，`song` 只有歌名、歌手與長度，`song.id` 是工作編號。
        #[serde(default)]
        pub job_id: Option<Id>,
        pub requested_by: Option<Profile>,
        pub singers: Vec<SingerSlot>,
        pub key: i8,
        pub rate: f32,
        /// 這次要不要顯示音高與評分。
        #[serde(default = "yes")]
        pub scoring: bool,
        pub added_at: UnixMs,
        /// 接力：每一句由誰唱。null 是大家一起唱（或只有一個人）。
        #[serde(default)]
        pub relay: Option<Relay>,
        /// 這次要錄音。每個人都看得到，也都能退出。
        #[serde(default)]
        pub record: bool,
        /// 這次不要錄音的人。
        #[serde(default)]
        pub unrecorded: Vec<Id>,
        /// 這次演唱時顯示大家送來的反應。
        #[serde(default = "yes")]
        pub reactions: bool,
        /// 只點一次的歌，唱完後留在曲庫。
        #[serde(default)]
        pub keep: bool,
    }
}
model! {
    pub struct Member {
        pub id: Id,
        pub kind: ClientKind,
        pub profile: Option<Profile>,
        pub mic: bool,
        pub latency_ms: Option<f32>,
        pub connected: bool,
        /// Chain 模式的順序，0 為領唱。
        pub order: u8,
        // 以下只用在 `RoomMode::Together`。
        /// 按了準備。換歌、斷線時取消。
        #[serde(default)]
        pub ready: bool,
        /// 不唱，只看和聽。換歌後不變。
        #[serde(default)]
        pub watching: bool,
        /// 目前這首歌在他的裝置上載入了百分之幾。null 是還沒開始。
        #[serde(default)]
        pub loaded: Option<u8>,
        /// 他自己聽到的伴奏升降幾個半音。null 是跟房間一樣。換歌時還原。
        #[serde(default)]
        pub key: Option<i8>,
    }
}
model! {
    /// 今晚的總分：在這個房間唱過的每一首加起來。
    pub struct Standing {
        pub profile: Profile,
        pub total: f32,
        pub songs: u32,
        /** 名次，從 1 開始，同分同名次 */
        pub rank: u32,
        /** 上一首結束時的名次。null 是第一次上榜 */
        pub was: Option<u32>,
    }
}
/// `Together` 一次最多幾個人唱，其他人旁觀。
pub const MAX_TOGETHER: usize = 8;
/// 可以送出的反應。
pub const REACTIONS: [&str; 9] =
    ["clap", "fire", "heart", "laugh", "party", "cry", "like", "rock", "star"];
model! {
    pub enum RoomPhase {
        Idle,
        Ready,
        Singing,
        Result,
    }
}
model! {
    pub struct HistoryItem {
        pub item: QueueItem,
        pub skipped: bool,
        pub finished_at: UnixMs,
        pub performances: Vec<Id>,
    }
}
model! {
    /// 一支正在當麥克風用的手機。
    pub struct PhoneMicState {
        /// 對應 `Room.mics` 的 id。
        pub mic_id: Id,
        pub member_id: Id,
        /// 聲音也從喇叭播出。預設關閉。
        pub speaker: bool,
        /// 被主持人靜音。
        pub muted: bool,
        pub latency_ms: Option<f32>,
        /// 網路不穩，聲音可能中斷。
        pub weak: bool,
    }
}
model! {
    /// 防嘯叫。
    #[derive(Default)]
    pub struct FeedbackState {
        /// 主持人的選擇，null 為自動。
        pub setting: Option<bool>,
        /// 目前正在壓制嘯叫的麥克風 id。
        pub active: Vec<Id>,
    }
}
model! {
    pub struct Room {
        pub id: Id,
        /// 6 位房號。
        pub code: String,
        /// 這台主機自己的房間；false 是線上房間。
        #[serde(default)]
        pub is_local: bool,
        pub name: String,
        pub mode: RoomMode,
        pub phase: RoomPhase,
        pub host: Option<Id>,
        pub members: Vec<Member>,
        pub queue: Vec<QueueItem>,
        pub current: Option<QueueItem>,
        /// 本次唱過與切掉的歌，新的在前，最多 200 首。
        #[serde(default)]
        pub history: Vec<HistoryItem>,
        /// 房主暫停點歌。
        #[serde(default)]
        pub queue_locked: bool,
        /// 可以復原上一個清單操作。
        #[serde(default)]
        pub can_undo: bool,
        /// 目前的派對規則，讓訪客的介面先知道哪些操作可用。
        #[serde(default)]
        pub party: PartySettings,
        pub transport: Transport,
        pub mics: Vec<MicConfig>,
        #[serde(default)]
        pub phone_mics: Vec<PhoneMicState>,
        #[serde(default)]
        pub feedback: FeedbackState,
        /// 所有人共用一支麥克風，分不出誰在唱：合唱只有一個共同的分數。見 `MicWiring::shared`。
        #[serde(default)]
        pub shared_mic: bool,
        /// `Together`：都準備好了，這個時間開唱。有人取消時回到 null。
        #[serde(default)]
        pub starts_at: Option<UnixMs>,
        /// `Together`：現在是今晚的第幾首。
        #[serde(default)]
        pub round: u32,
        /// `Together`：今晚的總分，高的在前。
        #[serde(default)]
        pub tonight: Vec<Standing>,
        /// 每次變更加 1，用來偵測漏訊息。
        pub revision: f64,
    }
}

model! {
    pub union ClientMessage {
        /// 連線後第一則。token 為登入憑證；沒有則為訪客。
        Hello {
            kind: ClientKind,
            room: Option<String>,
            token: Option<String>,
            name: Option<String>,
        },
        Ping {
            t: f64,
        },
        // 播放
        Play,
        Pause,
        Restart,
        Skip,
        Seek {
            position_ms: f64,
        },
        SetKey {
            key: i8,
        },
        SetRate {
            rate: f32,
        },
        SetMix {
            mix: Mix,
        },
        SetLoop {
            loop_ms: Option<(f64, f64)>,
        },
        SetFillIn {
            on: bool,
        },
        /// 見 `Transport.guide_voice`。
        SetGuideVoice {
            voice: Option<GuideVoice>,
        },
        // 清單
        /// `relay`：兩個人以上接力。`record` 省略時，接力要錄，其他看每個人自己的設定。
        Enqueue {
            song_id: Id,
            key: Option<i8>,
            next: bool,
            singers: Vec<SingerSlot>,
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            relay: Option<Relay>,
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            record: Option<bool>,
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            reactions: Option<bool>,
        },
        /// 整張歌單照順序加入待唱清單，略過還不能唱的歌。
        EnqueuePlaylist {
            playlist_id: Id,
            shuffle: bool,
        },
        Dequeue {
            item_id: Id,
        },
        MoveItem {
            item_id: Id,
            index: u32,
        },
        /// 結束目前歌曲，立刻播放這一首。
        PlayNow {
            item_id: Id,
        },
        ShuffleQueue,
        ClearQueue,
        /// 復原上一次刪除、清空、洗牌或移動。
        UndoQueue,
        LockQueue {
            on: bool,
        },
        /// 把待唱清單或已唱清單存成歌單。
        SaveQueue {
            name: String,
            history: bool,
        },
        UpdateItem {
            item_id: Id,
            key: Option<i8>,
            rate: Option<f32>,
            scoring: Option<bool>,
            singers: Option<Vec<SingerSlot>>,
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            reactions: Option<bool>,
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            keep: Option<bool>,
        },
        /// 改成接力、重新分配，或以 null 改回一起唱。
        SetRelay {
            item_id: Id,
            relay: Option<Relay>,
        },
        /// 這首歌要不要錄音。`profile_id` 是只改一個人，這時 `on` 為 false 表示他不要錄；不能替別人改回要錄。
        SetRecord {
            item_id: Id,
            on: bool,
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            profile_id: Option<Id>,
        },
        // 房間
        SetMode {
            mode: RoomMode,
        },
        /// 本機房間的另一個舞台接手當主畫面，由它播放聲音。
        MakeMainStage,
        /// `member_id` 省略時是自己。主持人可以排別人的順序、關掉別人的麥克風，但不能替別人開啟。
        SetMember {
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            member_id: Option<Id>,
            mic: Option<bool>,
            order: Option<u8>,
            latency_ms: Option<f32>,
            /** `Together`：準備好了。只有本人能改 */
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            ready: Option<bool>,
            /** `Together`：旁觀。主持人可以把別人改成旁觀，但不能替別人加入 */
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            watching: Option<bool>,
            /** 歌載入了百分之幾 */
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            loaded: Option<u8>,
            /** 自己聽到的伴奏要升降幾個半音 */
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            key: Option<i8>,
        },
        /// 主持人把人移出房間，五分鐘內不能再加入。
        RemoveMember {
            member_id: Id,
        },
        /// 主持人關閉線上房間。
        CloseRoom,
        /// 調整麥克風效果；自己正在用的麥克風都能調，其他需要房主。
        SetMicFx {
            mic_id: Id,
            fx: VoiceFx,
        },
        SetMicGain {
            mic_id: Id,
            gain_db: f32,
        },
        /// 手機麥克風。`speaker` 由本人或主持人切換，`muted` 只有主持人能改。
        SetPhoneMic {
            mic_id: Id,
            speaker: Option<bool>,
            muted: Option<bool>,
        },
        AssignMic {
            mic_id: String,
            profile_id: Option<Id>,
        },
        /// 換我唱：接手目前這首歌裡 `replace` 那一部的人，麥克風留在原本的位置；null 為加入一起唱。
        SingNow {
            replace: Option<Part>,
        },
        /// 防嘯叫，null 為自動。需要能管理房間。
        SetFeedbackGuard {
            on: Option<bool>,
        },
        /// `emoji` 是代號，只能是 `REACTIONS` 裡的。房主關閉、演唱的人不要、或送得太快時直接略過，不回傳錯誤。
        Reaction {
            emoji: String,
        },
        /// WebRTC 交涉，原樣轉送給 to。
        Signal {
            to: Id,
            data: String,
        },
        // 只有 Stage/Singer 會送
        /// 舞台每秒回報一次真實位置，伺服器據此修正 transport。
        Position {
            position_ms: f64,
            playing: bool,
        },
        Pitch {
            part: Part,
            frames: Vec<PitchFrame>,
        },
        Live {
            score: LiveScore,
        },
        Finished {
            result: Vec<Performance>,
        },
        DismissResult,
    }
}
model! {
    pub union ServerMessage {
        Welcome {
            member_id: Id,
            room: Room,
            server_time: UnixMs,
            /// WebRTC 用的伺服器。帳號密碼只給已登入的人。
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            ice_servers: Option<Vec<IceServer>>,
        },
        Pong {
            t: f64,
            server_time: UnixMs,
        },
        /// 完整房間狀態。任何變更都送一次。
        RoomState {
            room: Room,
        },
        /// 高頻訊息，不改變 revision。
        Transport {
            transport: Transport,
        },
        /// `member_id` 是送出的人；主機的原生音訊沒有。
        Pitch {
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            member_id: Option<Id>,
            part: Part,
            frames: Vec<PitchFrame>,
        },
        Live {
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            member_id: Option<Id>,
            score: LiveScore,
        },
        Result {
            performances: Vec<Performance>,
        },
        Reaction {
            member_id: Id,
            emoji: String,
        },
        Signal {
            from: Id,
            data: String,
        },
        Job {
            job: ImportJob,
        },
        SongUpdated {
            song: Song,
        },
        SongRemoved {
            song_id: Id,
        },
        PlaylistChanged {
            playlist_id: Id,
        },
        /// 輪播背景的清單或設定改變。內容和 `GET /backgrounds` 相同。
        BackgroundsChanged {
            backgrounds: Backgrounds,
        },
        /// skin 的清單、內容或主機用的 skin 改變。用 `GET /skins` 再讀一次。
        SkinsChanged,
        /// 主機的房間開始或停止播歌。每個房間都會收到，在線上房間的人才知道主機的喇叭正在出聲。
        HostPlaying {
            playing: bool,
        },
        /// 其他頁面用得到的設定改變了。不含內容；隨機等 0–3 秒再讀一次 `GET /info`，很多手機才不會同時來問。
        InfoChanged,
        /// 有人獲得徽章。
        BadgeEarned {
            profile: Profile,
            badge: Badge,
        },
        Error {
            error: ApiError,
        },
    }
}

impl Transport {
    pub fn position_at(&self, now: UnixMs) -> f64 {
        if self.playing {
            self.position_ms + (now - self.at) * self.rate as f64
        } else {
            self.position_ms
        }
    }
}
fn yes() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn messages_are_tagged_snake_case() {
        let m = ClientMessage::SetKey { key: -2 };
        assert_eq!(serde_json::to_string(&m).unwrap(), r#"{"type":"set_key","key":-2}"#);
        let p: ClientMessage = serde_json::from_str(r#"{"type":"play"}"#).unwrap();
        assert_eq!(p, ClientMessage::Play);
    }
    #[test]
    fn older_messages_leave_reactions_alone() {
        let m: ClientMessage = serde_json::from_str(r#"{"type":"update_item","item_id":"a","key":1,"rate":null,"scoring":null,"singers":null}"#).unwrap();
        assert!(matches!(m, ClientMessage::UpdateItem { reactions: None, .. }));
    }
    #[test]
    fn position_advances_with_rate() {
        let t = Transport {
            playing: true,
            position_ms: 1000.0,
            at: 0.0,
            rate: 0.5,
            ..Default::default()
        };
        assert_eq!(t.position_at(2000.0), 2000.0);
    }
}
