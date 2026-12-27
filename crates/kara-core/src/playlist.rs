use crate::{Id, ImportJob, Profile, Song, UnixMs};

model! {
    /// A playlist. Songs that are still processing can be added and become requestable
    /// automatically once done.
    pub struct Playlist {
        pub id: Id,
        pub name: String,
        pub owner: Option<Profile>,
        /// Everyone on the same server can view and request from it; only the owner can change it,
        /// unless collaborative.
        pub shared: bool,
        pub collaborative: bool,
        /// The list API does not include the items, only count.
        pub items: Vec<PlaylistItem>,
        pub count: u32,
        /// Number of songs that are ready to sing.
        pub ready: u32,
        pub duration_ms: f64,
        /// Covers of the first four songs, also provided by the list API.
        #[serde(default)]
        pub covers: Vec<PlaylistCover>,
        pub created_at: UnixMs,
        pub updated_at: UnixMs,
    }
}
model! {
    pub struct PlaylistCover {
        pub song_id: Id,
        pub path: Option<String>,
        pub color: Option<String>,
    }
}
model! {
    pub struct PlaylistItem {
        pub id: Id,
        /// null while the download has not finished; see job.
        pub song: Option<Song>,
        pub job: Option<ImportJob>,
        pub key: Option<i32>,
        pub added_by: Option<Id>,
        pub added_at: UnixMs,
    }
}
model! {
    pub enum OnDuplicate {
        Skip,
        Replace,
        KeepBoth,
    }
}
model! {
    /// Options for exporting a song file (.kara).
    pub struct ExportOptions {
        pub song_ids: Vec<Id>,
        pub playlist_id: Option<Id>,
        pub video: bool,
        /// The original mix; without it the file is smaller, but the recipient cannot separate it
        /// again.
        pub original: bool,
    }
}
model! {
    /// The content of a .kara as read, before it is actually imported.
    pub struct ArchiveInfo {
        pub upload_id: Id,
        pub playlist_name: Option<String>,
        pub songs: Vec<ArchiveSong>,
        pub bytes: f64,
    }
}
model! {
    pub struct ArchiveSong {
        pub index: u32,
        pub title: String,
        pub artist: String,
        pub duration_ms: u32,
        pub bytes: f64,
        pub has_video: bool,
        /// The library already has the same song.
        pub duplicate_of: Option<Id>,
        /// The reason when it is damaged or the version is too new.
        pub problem: Option<String>,
    }
}
