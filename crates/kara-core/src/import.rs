use crate::{ApiError, ErrorCode, Id, Lang, LyricOrigin, Platform, UnixMs};

model! {
    pub struct SearchHit {
        pub platform: Platform,
        pub external_id: String,
        pub url: String,
        pub title: String,
        pub uploader: String,
        pub duration_ms: Option<u32>,
        pub thumbnail: Option<String>,
        pub views: Option<f64>,
        /// The id when the library already has this song.
        pub song_id: Option<Id>,
        /// Only music servers state the album.
        #[serde(default)]
        pub album: Option<String>,
        /// Set when this is not a song but a list of them on a music server. Its `url` goes to
        /// `POST /import/resolve`, not into an import.
        #[serde(default)]
        pub list: Option<SongList>,
    }
}
model! {
    pub struct SongList {
        pub kind: SongListKind,
        /// Number of songs, when the server says so.
        pub count: Option<u32>,
    }
}
model! {
    pub enum SongListKind {
        Album,
        Playlist,
    }
}
model! {
    pub enum MusicServerKind {
        Jellyfin,
        /// Navidrome and everything else with the Subsonic API.
        Subsonic,
        Plex,
    }
}
impl MusicServerKind {
    pub fn platform(self) -> Platform {
        match self {
            Self::Jellyfin => Platform::Jellyfin,
            Self::Subsonic => Platform::Subsonic,
            Self::Plex => Platform::Plex,
        }
    }
}
model! {
    /// A connected music server. Songs on it have the address `library://<id>/<song>`. The sign-in
    /// is never part of any answer.
    pub struct MusicServer {
        pub id: Id,
        pub kind: MusicServerKind,
        pub name: String,
        /// Address and user name; only the owner gets them.
        pub url: Option<String>,
        pub username: Option<String>,
    }
}
model! {
    /// For Jellyfin `username` and `password`, or an API key as `token`. For Subsonic `username`
    /// and `password`. For Plex an address and a `token`, or `pin` and `machine` from the sign-in
    /// at plex.tv. The password is used once and not kept.
    pub struct ConnectMusicServer {
        pub kind: MusicServerKind,
        #[serde(default)]
        pub url: Option<String>,
        #[serde(default)]
        pub name: Option<String>,
        #[serde(default)]
        pub username: Option<String>,
        #[serde(default)]
        pub password: Option<String>,
        #[serde(default)]
        pub token: Option<String>,
        #[serde(default)]
        pub pin: Option<Id>,
        #[serde(default)]
        pub machine: Option<String>,
    }
}
model! {
    /// A code to enter at plex.tv/link.
    pub struct PlexPin {
        pub id: Id,
        pub code: String,
        pub expires_at: UnixMs,
    }
}
model! {
    pub struct PlexMachine {
        pub id: String,
        pub name: String,
        /// False for servers that somebody shares with this account.
        pub owned: bool,
    }
}
model! {
    /// `machines` is null until the code has been entered.
    pub struct PlexSignIn {
        pub machines: Option<Vec<PlexMachine>>,
    }
}
model! {
    pub union ImportSource {
        Url {
            url: String,
        },
        /// A local path on the server, available to the owner only.
        File {
            path: String,
        },
        /// Uploaded first with POST /uploads.
        Upload {
            upload_id: Id,
        },
        /// A song on the song library host; needed only when `Song.away` is true.
        Library {
            song_id: Id,
        },
    }
}
model! {
    /// Full: separation, recognition, alignment, pitch and scoring. Simple: no models are run; only
    /// plays the music, the video and the lyrics found by search.
    #[derive(Default)]
    pub enum ImportMode {
        #[default]
        Full,
        Simple,
    }
}
model! {
    pub struct ImportRequest {
        pub source: ImportSource,
        pub title: Option<String>,
        pub artist: Option<String>,
        pub lang: Option<Lang>,
        pub keep_video: Option<bool>,
        /// Lyrics provided directly by the user (plain text or LRC).
        pub lyrics: Option<String>,
        /// Add to this room's queue automatically after separation finishes.
        pub enqueue_room: Option<Id>,
        /// Also add to this playlist.
        #[serde(default)]
        pub playlist_id: Option<Id>,
        #[serde(default)]
        pub mode: ImportMode,
        /// One-time: deleted automatically after it has been sung.
        #[serde(default)]
        pub temporary: bool,
        /// A song requested for a room: nobody is watching the import page, so it does not stop to
        /// wait when models are missing. The server fills this in from `enqueue_room`; clients do
        /// not need to send it.
        #[serde(default)]
        pub for_room: bool,
        /// Do not download anything longer than this (minutes). The server fills it in from the
        /// party rules and the sender; a value sent by a client is ignored.
        #[serde(default)]
        pub max_minutes: Option<u32>,
        /// The length given in the search result, shown in the queue before downloading.
        #[serde(default)]
        pub duration_ms: Option<u32>,
        /// The title given in the search result. Only shown before downloading and does not affect
        /// title recognition; use `title` for a confirmed title.
        #[serde(default)]
        pub shown_title: Option<String>,
        /// A one-time song requested for a room that stays in the library after it has been sung.
        /// Ignored when sent by someone who cannot import into the library.
        #[serde(default)]
        pub keep: Option<bool>,
        /// Whether the user says that it is a duet, see `Song.duet`.
        #[serde(default)]
        pub duet: Option<bool>,
        /// Another computer redoes one of its songs: process this recording even if it is in the
        /// library already. Ignored when sent by a client.
        #[serde(default)]
        pub again: bool,
    }
}
model! {
    pub enum Stage {
        Fetch,
        Separate,
        Lyrics,
        Transcribe,
        Verify,
        Align,
        Melody,
        Package,
    }
}
model! {
    #[derive(Default)]
    pub enum StageState {
        #[default]
        Pending,
        Running,
        Done,
        Skipped,
        Failed,
    }
}
model! {
    pub struct StageStatus {
        pub stage: Stage,
        pub state: StageState,
        /// 0–1
        pub progress: f32,
        /// Completed / total, e.g. line 31 of 48.
        pub done: Option<u32>,
        pub total: Option<u32>,
    }
}
model! {
    pub enum JobState {
        Queued,
        Running,
        WaitingForGpu,
        WaitingForHost,
        DownloadingModel,
        /** Waiting for the user to decide about missing models, see `needs_models`. */
        WaitingForModels,
        Done,
        Failed,
        Cancelled,
    }
}
model! {
    pub struct GpuWait {
        pub needed_mb: u32,
        pub free_mb: u32,
        /// Has been waiting for about a minute, and the "balanced" models need less memory.
        #[serde(default)]
        pub try_smaller: bool,
    }
}
impl GpuWait {
    /// Whether a difference is visible on screen: GB to one decimal place, rounding the required
    /// amount up and truncating the free amount, so it never shows equal required and free memory
    /// while still waiting.
    pub fn looks_like(&self, o: &Self) -> bool {
        let shown =
            |w: &Self| ((w.needed_mb * 10).div_ceil(1024), w.free_mb * 10 / 1024, w.try_smaller);
        shown(self) == shown(o)
    }
}
model! {
    pub struct ImportJob {
        pub id: Id,
        pub song_id: Option<Id>,
        pub title: String,
        pub artist: String,
        pub thumbnail: Option<String>,
        pub state: JobState,
        #[serde(default)]
        pub mode: ImportMode,
        #[serde(default)]
        pub temporary: bool,
        /// Automatically added to the room where it was requested once it can be sung.
        #[serde(default)]
        pub for_room: bool,
        /// For a song requested for a room, the requester is asked to confirm which song it is as
        /// soon as the video information is read, while it is still downloading. The first entry is
        /// the one currently in use. Without an answer it is processed and queued as usual; answer
        /// with POST /imports/{id}/info. null after the job ends.
        #[serde(default)]
        pub asks_name: Option<InfoRequest>,
        /// Name of the compute host processing it; None when processed locally.
        #[serde(default)]
        pub host: Option<String>,
        /// When downloading from the song library, which library song this is; None for a normal
        /// import.
        #[serde(default)]
        pub library_song: Option<Id>,
        /// When the song cannot be identified, ask the user to confirm or fill in the song
        /// information. The job does not stop for this.
        #[serde(default)]
        pub needs_info: Option<InfoRequest>,
        /// Asks the person importing to roughly check the title, artist and lyrics. Appears as soon
        /// as a lyrics source is chosen and is null after confirmation. The job does not stop for
        /// this. Only songs newly added to the library have it; one-time requests and songs already
        /// in the library do not.
        #[serde(default)]
        pub review: Option<SongReview>,
        /// Needs models that are not installed yet. The job stops here to wait for the user's
        /// decision, and other songs carry on.
        #[serde(default)]
        pub needs_models: Option<ModelRequest>,
        /// How much more memory is needed in `waiting_for_gpu`; null in other states.
        #[serde(default)]
        pub gpu: Option<GpuWait>,
        #[serde(default)]
        pub notes: Vec<JobNote>,
        pub stages: Vec<StageStatus>,
        pub progress: f32,
        pub eta_ms: Option<f64>,
        pub error: Option<ApiError>,
        pub requested_by: Option<Id>,
        pub created_at: UnixMs,
        pub finished_at: Option<UnixMs>,
    }
}
model! {
    pub struct LyricCandidate {
        pub origin: LyricOrigin,
        pub external_id: String,
        pub title: String,
        pub artist: String,
        pub duration_ms: Option<u32>,
        pub has_line_sync: bool,
        pub has_word_sync: bool,
        /// How well it matches what the model heard, 0-1; null when not checked yet.
        pub match_score: Option<f32>,
        pub preview: String,
    }
}

model! {
    /// The compute host status as seen from this computer.
    pub struct ComputeStatus {
        pub online: bool,
        pub name: String,
        pub version: String,
        pub gpu: Option<String>,
        pub queued: u32,
        #[serde(default)]
        pub error: Option<ApiError>,
        /// Whether it processes new songs for other computers.
        #[serde(default)]
        pub process: bool,
        /// Number of songs when the whole library is shared.
        #[serde(default)]
        pub songs: Option<u32>,
        /// The hosts a new song passes through; the first is that machine itself and the last one
        /// does the processing.
        #[serde(default)]
        pub path: Vec<ComputeHop>,
        /// The hosts that machine passes new songs on to, including those further down.
        #[serde(default)]
        pub hosts: Vec<ComputeHop>,
        /// Jobs being processed or queued, not counting those waiting for a user decision. Older
        /// versions lack this field.
        #[serde(default)]
        pub busy: Option<u32>,
        /// How many songs are processed at once; 0 means an older version, unknown.
        #[serde(default)]
        pub parallel: u32,
        /// The level actually used, never auto.
        #[serde(default)]
        pub tier: Option<crate::ModelTier>,
    }
}
model! {
    /// A paired processing host.
    pub struct ComputeHostState {
        pub url: String,
        pub name: String,
        /** Number of songs being processed for this machine. */
        pub jobs: u32,
        pub status: ComputeStatus,
    }
}
model! {
    pub struct ComputeHop {
        pub id: Id,
        pub name: String,
        #[serde(default)]
        pub gpu: Option<String>,
    }
}
model! {
    /// The state between this machine and the song library host.
    pub struct ComputeLibrary {
        pub online: bool,
        pub name: String,
        /// The total in the song library, those already on this machine, and those waiting to be
        /// sent to the song library.
        pub total: u32,
        pub here: u32,
        pub to_send: u32,
        /// Songs this machine already had that have not been sent to the song library; the user
        /// needs to decide.
        pub older: u32,
        /// Size not downloaded yet.
        pub missing_bytes: f64,
        /// Space taken by the songs downloaded to this machine.
        #[serde(default)]
        pub used_bytes: f64,
        /// The song being transferred.
        #[serde(default)]
        pub now: Option<LibraryTransfer>,
        #[serde(default)]
        pub error: Option<ApiError>,
    }
}
model! {
    pub struct LibraryTransfer {
        pub title: String,
        pub upload: bool,
        pub progress: f32,
    }
}
model! {
    pub struct ComputePlaylist {
        pub id: Id,
        pub name: String,
        /** On which host. */
        #[serde(default)]
        pub host: String,
        pub count: u32,
        pub missing: u32,
        pub missing_bytes: f64,
    }
}
model! {
    pub enum SyncState {
        Running,
        Waiting,
        Stopped,
        Done,
        Failed,
    }
}
model! {
    /// Progress of downloading playlists from the compute host to this computer.
    pub struct ComputeSync {
        pub state: SyncState,
        pub playlist_ids: Vec<Id>,
        pub done: u32,
        pub total: u32,
        pub bytes_done: f64,
        pub bytes_total: f64,
        #[serde(default)]
        pub eta_ms: Option<f64>,
        #[serde(default)]
        pub error: Option<ApiError>,
    }
}
model! {
    pub struct ComputeClient {
        pub id: Id,
        pub name: String,
        pub created_at: UnixMs,
        #[serde(default)]
        pub last_seen_at: Option<UnixMs>,
    }
}
model! {
    /// Sharing settings on the compute host side.
    pub struct ComputeShare {
        pub enabled: bool,
        /// Process new songs for other computers.
        pub process: bool,
        /// Other computers can use the whole library and can also save new songs into it.
        pub library: bool,
        pub keep: bool,
        pub playlists: Vec<Id>,
        pub urls: Vec<String>,
        pub code: Option<String>,
        pub code_expires_at: Option<UnixMs>,
        pub clients: Vec<ComputeClient>,
    }
}

model! {
    /// Things worth telling the user that are not errors.
    pub enum JobNote {
        /// The language model timed out or failed while reading the title, so rules were used
        /// instead.
        TitleByRules,
        /// The new lyrics are ready; the song is being sung, so they are swapped in after it ends.
        AfterSong,
        /// A song requested for a room was missing models; it did not wait for anyone to decide and
        /// was finished with what is installed.
        WithoutModels,
    }
}
model! {
    /// A model, tool (e.g. "ffmpeg") or Python environment ("python-env") that is not installed
    /// yet.
    pub struct NeededItem {
        pub id: Id,
        pub name: String,
        pub bytes: f64,
    }
}
model! {
    pub struct ModelRequest {
        pub items: Vec<NeededItem>,
        /// The language of this song is not among the configured singing languages; if so, the UI
        /// has to explain.
        pub lang: Option<Lang>,
        /// "Use the installed models" can be chosen.
        pub can_use_installed: bool,
        /// "Skip recognition and use only the lyrics found" can be chosen.
        pub can_skip: bool,
        /// Why the last download failed.
        pub error: Option<ApiError>,
    }
}
model! {
    /// Applies to this song only; `Download` allows only the items on the list.
    pub enum ModelAnswer {
        Download,
        UseInstalled,
        LyricsOnly,
    }
}
model! {
    /// The reason for asking the user to check. The UI explains it in one sentence and shows no
    /// percentage. A TV size or shortened version is not a doubt in itself.
    pub enum Doubt {
        /// The title is a guess.
        TitleUnsure,
        ArtistUnsure,
        /// The language cannot be made out, or what is heard differs from the language of the
        /// lyrics. Does not appear when the user has specified it.
        LangUnsure,
        /// No source has lyrics, or none of those found match.
        NoLyrics,
        /// No vocals are heard in the whole song; it is treated as instrumental.
        NoVoice,
        /// The song length for the lyrics differs from this file, and it is not simply a shortened
        /// cut.
        LengthDiffers,
        /// What is heard does not match the lyrics well.
        LowMatch,
        /// It may be another version of the same song, such as a cover or a live performance.
        OtherVersion,
        /// The mismatch with the lyrics was only heard after confirmation. At most once per song.
        ChangedAfterConfirm,
    }
}
model! {
    /// The lyrics about to be used.
    pub struct ReviewLyrics {
        pub origin: LyricOrigin,
        /// Empty string for lyrics pasted by the user or obtained by recognition.
        pub external_id: String,
        /// The title and artist on the source website.
        pub title: String,
        pub artist: String,
        pub duration_ms: Option<u32>,
        pub lines: u32,
        /// When the first line starts; null without timing information.
        pub first_line_ms: Option<u32>,
        /// Up to the first 6 lines, separated by newlines.
        pub preview: String,
        pub has_line_sync: bool,
        pub has_word_sync: bool,
        pub has_translation: bool,
        /// Same as `LyricCandidate.match_score`; null for transcribed or pasted lyrics, and when
        /// nothing has been heard yet.
        #[serde(default)]
        pub match_score: Option<f32>,
    }
}
model! {
    /// What the person importing is asked to check before the song joins the library. Updated once
    /// after listening.
    pub struct SongReview {
        pub title: String,
        pub artist: String,
        pub lang: Lang,
        pub duration_ms: u32,
        pub lyrics: Option<ReviewLyrics>,
        /// Other lyrics that can be used instead, at most 12.
        pub others: Vec<LyricCandidate>,
        pub guesses: Vec<SongGuess>,
        /// Already compared with what was heard.
        pub heard: bool,
        pub doubts: Vec<Doubt>,
        /// The keywords used for the last lyrics search.
        pub query: String,
        /// The lyrics obtained by recognition can be used instead: confirm with
        /// `candidate: { origin: "model", external_id: "" }`.
        pub can_transcribe: bool,
        /// File name of the original song in the song package for preview. null while the song has
        /// not been fetched to this computer.
        pub original: Option<String>,
        /// The original name of the imported file; URLs have none. When the file has no song
        /// information, `title` and `artist` are empty and this can serve as a hint.
        #[serde(default)]
        pub file_name: Option<String>,
        /// When singing starts; null when nothing has been heard yet or nobody sings.
        #[serde(default)]
        pub first_voice_ms: Option<u32>,
        /// See `Song.duet_model`. Only a suggestion; does not affect the import.
        #[serde(default)]
        pub duet_model: Option<String>,
    }
}
model! {
    /// GET /songs/{id}/review: the current title, artist and lyrics of a library song, used to fix
    /// "wrong lyrics".
    pub struct SongFix {
        pub review: SongReview,
        /// The lyrics have been edited by hand, and changing lyrics would lose the edits. Tell the
        /// user first, then send with `discard_edits: true`.
        pub edited: bool,
        /// Can go back to before the last fix.
        pub can_undo: bool,
        /// A fix that is still running.
        pub job_id: Option<Id>,
    }
}
model! {
    /// POST /songs/{id}/fix and /fix/undo. `job` is null when no step needs to be rerun (e.g. only
    /// the title changed). Until the job finishes, the song is sung with the previous lyrics as
    /// usual; on failure the previous ones also stay.
    pub struct FixResult {
        pub song: crate::Song,
        pub job: Option<ImportJob>,
    }
}
model! {
    /// POST /songs/{id}/fix/undo. If there were manual edits after the last fix,
    /// `discard_edits: true` is required.
    #[derive(Default)]
    #[serde(default)]
    pub struct UndoRequest {
        pub discard_edits: bool,
    }
}
model! {
    pub struct CandidateRef {
        pub origin: LyricOrigin,
        pub external_id: String,
    }
}
model! {
    /// POST /imports/{id}/confirm and POST /songs/{id}/fix. A missing field means keep the current
    /// content; all missing means everything is correct. Only one of `lyrics` and `candidate` may
    /// be given. When there is currently no title or artist, these two fields must be filled in.
    #[derive(Default)]
    #[serde(default)]
    pub struct ConfirmRequest {
        pub title: Option<String>,
        /// Empty string means no artist.
        pub artist: Option<String>,
        pub lang: Option<Lang>,
        /// Plain text or LRC.
        pub lyrics: Option<String>,
        pub candidate: Option<CandidateRef>,
        /// `/fix` only: whether the stage should hide the lyrics. Display is restored automatically
        /// when switching to other lyrics.
        pub hide_lyrics: Option<bool>,
        /// `/fix` only: swap in immediately even while the song is being sung, without waiting for
        /// it to end. Does not apply to songs in a relay.
        pub now: bool,
        /// `/fix` only: agree to lose lyrics edited by hand.
        pub discard_edits: bool,
    }
}
impl ConfirmRequest {
    /// No change to the title, artist, language or lyrics.
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.artist.is_none()
            && self.lang.is_none()
            && self.lyrics.is_none()
            && self.candidate.is_none()
    }
}
model! {
    /// The result for each song of POST /imports/confirm; exactly one of `job` and `error` is
    /// present.
    pub struct ConfirmResult {
        pub id: Id,
        pub job: Option<ImportJob>,
        pub error: Option<ApiError>,
    }
}
model! {
    /// POST /imports/{id}/search. With `query`, searches it as is; without it, searches title plus
    /// artist, using the current values for those not filled in.
    #[derive(Default)]
    #[serde(default)]
    pub struct LyricSearch {
        pub query: Option<String>,
        pub title: Option<String>,
        pub artist: Option<String>,
    }
}
model! {
    pub struct SourceFailure {
        pub origin: LyricOrigin,
        pub code: ErrorCode,
    }
}
model! {
    #[derive(Default)]
    pub struct LyricSearchResult {
        pub candidates: Vec<LyricCandidate>,
        /// Sources that did not respond or rate-limited this time; results from other sources are
        /// returned as usual.
        pub failed: Vec<SourceFailure>,
    }
}
model! {
    pub enum GuessSource {
        Tags,
        FileName,
        VideoTitle,
        Heard,
    }
}
model! {
    pub struct SongGuess {
        pub title: String,
        pub artist: String,
        pub source: GuessSource,
        pub confidence: f32,
        #[serde(default)]
        pub origin: Option<LyricOrigin>,
    }
}
model! {
    #[derive(Default)]
    pub struct InfoRequest {
        pub guesses: Vec<SongGuess>,
    }
}
impl InfoRequest {
    /// The title or artist cannot be read. `ConfirmMode::Unsure` asks only in this case.
    pub fn unclear(&self) -> bool {
        self.guesses.first().is_none_or(|g| g.title.trim().is_empty() || g.artist.trim().is_empty())
    }
}
