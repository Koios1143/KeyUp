use crate::{Id, ImportJob, Profile, Song, UnixMs};

model! {
    /// 歌單。可以先放還在處理的歌，處理完自動變成可點。
    pub struct Playlist {
        pub id: Id,
        pub name: String,
        pub owner: Option<Profile>,
        /// 同伺服器的人都能看和點；只有擁有者能改，除非 collaborative。
        pub shared: bool,
        pub collaborative: bool,
        /// 列表 API 不含內容，只有 count。
        pub items: Vec<PlaylistItem>,
        pub count: u32,
        /// 已經可以唱的首數。
        pub ready: u32,
        pub duration_ms: f64,
        /// 前四首歌的封面，列表 API 也會提供。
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
        /// 尚未完成下載時為 null，看 job。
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
    /// 匯出歌曲檔（.kara）的選項。
    pub struct ExportOptions {
        pub song_ids: Vec<Id>,
        pub playlist_id: Option<Id>,
        pub video: bool,
        /// 原曲混音；不含時檔案較小，但對方無法重新分離。
        pub original: bool,
    }
}
model! {
    /// 讀取 .kara 後、正式匯入前的內容。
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
        /// 曲庫已有相同歌曲。
        pub duplicate_of: Option<Id>,
        /// 損壞或版本太新時的原因。
        pub problem: Option<String>,
    }
}
