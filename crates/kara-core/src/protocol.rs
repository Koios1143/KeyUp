//! Room state and WebSocket messages. The server is the only source of state: any device sends a
//! `ClientMessage`, and the server applies it and then broadcasts a `ServerMessage`.

use crate::{
    ApiError, Backgrounds, Badge, GuideVoice, IceServer, Id, ImportJob, LiveScore, MicConfig, Part,
    PartySettings, Performance, PitchFrame, Profile, Song, UnixMs, VoiceFx,
};

model! {
    pub enum ClientKind {
        /** The main screen that plays the video and sound. */
        Stage,
        /** Phone remote. */
        Remote,
        /** Online participant who plays locally and sings. */
        Singer,
        /** Watch only. */
        Viewer,
    }
}
model! {
    #[derive(Default)]
    pub enum RoomMode {
        #[default]
        Local,
        /**
         * Default for online rooms: everyone sings the same song at once and is scored separately.
         * Singers cannot hear each other; only watchers hear them.
         */
        Together,
        /** One song per person. */
        Turns,
        /** One line per person. */
        Split,
        /** Singing together with the leader first and the others delayed in turn. */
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
    /// Position estimate: while playing, current position = position_ms + (current server time -
    /// at) × rate.
    pub struct Transport {
        pub playing: bool,
        pub position_ms: f64,
        pub at: UnixMs,
        pub rate: f32,
        /// Semitones, -12..=12.
        pub key: i8,
        pub mix: Mix,
        pub loop_ms: Option<(f64, f64)>,
        /// The original vocals fill in when the singing stops.
        pub fill_in: bool,
        /// Guide vocals play only this person's voice (volume is still `mix.lead`), without backing
        /// vocals. null is everyone. Only works for songs whose `song.stems` has `male` and
        /// `female`; reset on song change.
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
        /** A new person each line. */
        #[default]
        Line,
        /** A new person each section. */
        Section,
        Random,
        /** Assigned by hand. */
        Custom,
    }
}
model! {
    /// Relay. `plan` has one character per line, in the same order as `Chart.lines`: `a`-`h` means
    /// the person with that part sings, `*` means singing together. Filled in by the server; only
    /// `Custom` uses what the client sends. A length that differs from the lyrics is treated as no
    /// relay.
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
        /// Still being prepared; the value is the import job id; null once it can be sung. When its
        /// turn comes, a later song that is ready is sung first. While the song is still
        /// downloading, `song` has only the title, artist and length, and `song.id` is the job id.
        #[serde(default)]
        pub job_id: Option<Id>,
        pub requested_by: Option<Profile>,
        pub singers: Vec<SingerSlot>,
        pub key: i8,
        pub rate: f32,
        /// Whether to show the pitch guide and scoring this time.
        #[serde(default = "yes")]
        pub scoring: bool,
        pub added_at: UnixMs,
        /// Relay: who sings each line. null means everyone sings together (or there is only one
        /// person).
        #[serde(default)]
        pub relay: Option<Relay>,
        /// Record this time. Everyone can see it and can opt out.
        #[serde(default)]
        pub record: bool,
        /// People who do not want to be recorded this time.
        #[serde(default)]
        pub unrecorded: Vec<Id>,
        /// Show the reactions people send during this performance.
        #[serde(default = "yes")]
        pub reactions: bool,
        /// A song requested only once that stays in the library after it has been sung.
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
        /// Order in Chain mode, 0 is the leader.
        pub order: u8,
        // The following is only used in `RoomMode::Together`.
        /// Has pressed ready. Cleared on song change or disconnect.
        #[serde(default)]
        pub ready: bool,
        /// Not singing, only watching and listening. Kept across song changes.
        #[serde(default)]
        pub watching: bool,
        /// What percentage of the current song has loaded on their device. null means not started.
        #[serde(default)]
        pub loaded: Option<u8>,
        /// How many semitones the backing track they hear is shifted. null follows the room. Reset
        /// on song change.
        #[serde(default)]
        pub key: Option<i8>,
    }
}
model! {
    /// Tonight's total score: every song sung in this room added together.
    pub struct Standing {
        pub profile: Profile,
        pub total: f32,
        pub songs: u32,
        /** Position, starting from 1; equal scores share a position. */
        pub rank: u32,
        /** Position at the end of the previous song. null means first time on the board. */
        pub was: Option<u32>,
    }
}
/// The maximum number of people singing at once in `Together`; the others watch.
pub const MAX_TOGETHER: usize = 8;
/// The reactions that can be sent.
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
    /// A phone being used as a microphone.
    pub struct PhoneMicState {
        /// Matches an id in `Room.mics`.
        pub mic_id: Id,
        pub member_id: Id,
        /// The voice is also played through the speakers. Off by default.
        pub speaker: bool,
        /// Muted by the room host.
        pub muted: bool,
        pub latency_ms: Option<f32>,
        /// Unstable network; the sound may drop out.
        pub weak: bool,
    }
}
model! {
    /// Howling prevention.
    #[derive(Default)]
    pub struct FeedbackState {
        /// The room host's choice; null is automatic.
        pub setting: Option<bool>,
        /// Ids of the microphones whose howling is currently being suppressed.
        pub active: Vec<Id>,
    }
}
model! {
    pub struct Room {
        pub id: Id,
        /// 6-digit room code.
        pub code: String,
        /// A room on this host itself; false means an online room.
        #[serde(default)]
        pub is_local: bool,
        pub name: String,
        pub mode: RoomMode,
        pub phase: RoomPhase,
        pub host: Option<Id>,
        pub members: Vec<Member>,
        pub queue: Vec<QueueItem>,
        pub current: Option<QueueItem>,
        /// Songs sung and skipped this session, newest first, at most 200.
        #[serde(default)]
        pub history: Vec<HistoryItem>,
        /// The owner has paused requests.
        #[serde(default)]
        pub queue_locked: bool,
        /// The last queue operation can be undone.
        #[serde(default)]
        pub can_undo: bool,
        /// The current party rules, so that guests' UI knows in advance which operations are
        /// available.
        #[serde(default)]
        pub party: PartySettings,
        pub transport: Transport,
        pub mics: Vec<MicConfig>,
        #[serde(default)]
        pub phone_mics: Vec<PhoneMicState>,
        #[serde(default)]
        pub feedback: FeedbackState,
        /// Everyone shares one microphone, so it cannot tell who is singing: singing together has
        /// only one common score. See `MicWiring::shared`.
        #[serde(default)]
        pub shared_mic: bool,
        /// `Together`: everyone is ready, and singing starts at this time. Returns to null when
        /// someone cancels.
        #[serde(default)]
        pub starts_at: Option<UnixMs>,
        /// `Together`: which song of the night this is.
        #[serde(default)]
        pub round: u32,
        /// `Together`: tonight's total scores, highest first.
        #[serde(default)]
        pub tonight: Vec<Standing>,
        /// Incremented on every change, used to detect missed messages.
        pub revision: f64,
    }
}

model! {
    pub union ClientMessage {
        /// The first message after connecting. token is the sign-in credential; without it the
        /// sender is a guest.
        Hello {
            kind: ClientKind,
            room: Option<String>,
            token: Option<String>,
            name: Option<String>,
        },
        Ping {
            t: f64,
        },
        // Playback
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
        /// See `Transport.guide_voice`.
        SetGuideVoice {
            voice: Option<GuideVoice>,
        },
        // Queue
        /// `relay`: a relay with two or more people. When `record` is omitted, a relay is recorded;
        /// otherwise each person's own setting applies.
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
        /// Adds a whole playlist to the queue in order, skipping songs that cannot be sung yet.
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
        /// Ends the current song and plays this one immediately.
        PlayNow {
            item_id: Id,
        },
        ShuffleQueue,
        ClearQueue,
        /// Undoes the last remove, clear, shuffle or move.
        UndoQueue,
        LockQueue {
            on: bool,
        },
        /// Saves the queue or the sung list as a playlist.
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
        /// Switches to a relay, reassigns it, or goes back to singing together with null.
        SetRelay {
            item_id: Id,
            relay: Option<Relay>,
        },
        /// Whether to record this song. `profile_id` changes only one person, in which case `on`
        /// false means they do not want to be recorded; another person cannot be switched back to
        /// recording.
        SetRecord {
            item_id: Id,
            on: bool,
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            profile_id: Option<Id>,
        },
        // Room
        SetMode {
            mode: RoomMode,
        },
        /// Another stage of a local room takes over as the main screen and plays the sound.
        MakeMainStage,
        /// Without `member_id` it means oneself. The room host can reorder other people and turn
        /// off their microphones, but cannot turn them on for them.
        SetMember {
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            member_id: Option<Id>,
            mic: Option<bool>,
            order: Option<u8>,
            latency_ms: Option<f32>,
            /** `Together`: ready. Only the person can change it. */
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            ready: Option<bool>,
            /**
             * `Together`: watching. The room host can switch others to watching, but cannot join
             * for them.
             */
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            watching: Option<bool>,
            /** Percentage of the song loaded. */
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            loaded: Option<u8>,
            /** How many semitones to shift the backing track one hears. */
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            key: Option<i8>,
        },
        /// The room host removes a person from the room; they cannot rejoin for five minutes.
        RemoveMember {
            member_id: Id,
        },
        /// The room host closes the online room.
        CloseRoom,
        /// Adjusts microphone effects; anyone can adjust the microphone they are using, others
        /// require the owner.
        SetMicFx {
            mic_id: Id,
            fx: VoiceFx,
        },
        SetMicGain {
            mic_id: Id,
            gain_db: f32,
        },
        /// Phone microphone. `speaker` can be toggled by the person or the room host; only the room
        /// host can change `muted`.
        SetPhoneMic {
            mic_id: Id,
            speaker: Option<bool>,
            muted: Option<bool>,
        },
        AssignMic {
            mic_id: String,
            profile_id: Option<Id>,
        },
        /// My turn: take over the part of the person `replace` in the current song, with the
        /// microphone staying where it is; null joins to sing together.
        SingNow {
            replace: Option<Part>,
        },
        /// Howling prevention, null is automatic. Requires permission to manage the room.
        SetFeedbackGuard {
            on: Option<bool>,
        },
        /// `emoji` is a code and must be one of `REACTIONS`. When the owner has turned reactions
        /// off, the singer does not want them, or they are sent too fast, they are silently dropped
        /// without an error.
        Reaction {
            emoji: String,
        },
        /// WebRTC negotiation, forwarded unchanged to `to`.
        Signal {
            to: Id,
            data: String,
        },
        // Sent only by Stage/Singer
        /// The stage reports its actual position once per second, and the server corrects the
        /// transport from it.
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
            /// Servers used for WebRTC. The username and password are only given to signed-in
            /// users.
            #[serde(default)]
            #[cfg_attr(feature = "ts", ts(optional = nullable))]
            ice_servers: Option<Vec<IceServer>>,
        },
        Pong {
            t: f64,
            server_time: UnixMs,
        },
        /// The full room state. Sent once on every change.
        RoomState {
            room: Room,
        },
        /// High-frequency message that does not change revision.
        Transport {
            transport: Transport,
        },
        /// `member_id` is the sender; the host's native audio has none.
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
        /// The list or settings of the rotating background changed. The content is the same as
        /// `GET /backgrounds`.
        BackgroundsChanged {
            backgrounds: Backgrounds,
        },
        /// The list or content of the skins, or the skin used by the host, changed. Read again with
        /// `GET /skins`.
        SkinsChanged,
        /// The host's room started or stopped playing songs. Every room receives it, so that people
        /// in online rooms know the host's speakers are making sound.
        HostPlaying {
            playing: bool,
        },
        /// Settings used by other pages changed. Carries no content; wait a random 0-3 seconds
        /// before reading `GET /info` again, so that many phones do not ask at the same time.
        InfoChanged,
        /// Someone earned a badge.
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
