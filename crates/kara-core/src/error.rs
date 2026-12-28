model! {
    /// A stable error code. The UI shows translated text according to the code and never shows
    /// message directly.
    pub enum ErrorCode {
        NotFound,
        InvalidInput,
        Unauthorized,
        Forbidden,
        Conflict,
        RateLimited,
        Offline,
        SourceUnavailable,
        SourceNeedsLogin,
        SourceGeoBlocked,
        SourceToolOutdated,
        UnsupportedFormat,
        DiskFull,
        GpuOutOfMemory,
        ModelMissing,
        ModelFailed,
        WorkerUnavailable,
        LyricsNotFound,
        AudioDeviceUnavailable,
        FeatureDisabled,
        Cancelled,
        Internal,
        QueueDuplicate,
        QueueLimit,
        QueueFull,
        QueueLocked,
        SongNotReady,
        RoomFull,
        /// The maximum number of rooms has been reached.
        RoomLimit,
        /// Removed from the room by the room host; cannot rejoin for a while.
        RemovedFromRoom,
        /// The room has been closed.
        RoomClosed,
        /// The correct room code is required.
        RoomCodeRequired,
        /// The account is still waiting for the owner's approval.
        ApprovalPending,
        /// When other devices can connect, the owner's PIN must be at least 6 characters.
        PinTooShort,
        /// Too many connections opened by the same network address or account.
        TooManyConnections,
        /// This person's total upload quota has been reached.
        UploadQuota,
        /// A single file exceeds the size limit.
        FileTooLarge,
        /// The song exceeds the length limit of the party rules; the number of minutes is in
        /// [`ApiError::limit`].
        SongTooLong,
        /// The maximum number of files for the rotating background has been reached.
        BackgroundLimit,
        /// The skin file is broken or incomplete, or contains a file that is not accepted.
        SkinInvalid,
        /// The skin was made by a newer version of the program.
        SkinNewer,
        /// `style.css` contains constructs that are not accepted, listed in [`ApiError::css`].
        SkinCss,
        /// The limit on the number of skins, number of files or size has been reached.
        SkinLimit,
        /// The sound effect is too long or cannot be read.
        SkinSound,
        /// Tools need to be downloaded first and the user has not agreed yet. The items are in
        /// [`ApiError::items`].
        ToolsMissing,
        /// A file that was just downloaded stays held by another program, usually antivirus
        /// software checking it. The downloaded file is kept.
        FileHeld,
        /// A music server does not answer.
        MusicServerOffline,
        /// The music server refuses the user name, password, key or token.
        MusicServerLogin,
        /// Something answers at the address, but not the chosen kind of server.
        MusicServerKind,
        /// The certificate of the music server is not trusted, has expired or has another name.
        MusicServerCertificate,
        /// The account on the music server is not allowed to download files.
        MusicServerDenied,
        /// The song belongs to a music server that is no longer connected.
        MusicServerGone,
    }
}

model! {
    /// Queue limit: `max` songs; for `SongTooLong`, a number of minutes. `personal` means the owner
    /// set it for this account; otherwise it is the rule for everyone.
    pub struct LimitHit {
        pub max: u32,
        pub personal: bool,
        pub name: Option<String>,
    }
}

model! {
    /// Shared by REST error responses and WebSocket errors.
    pub struct ApiError {
        pub code: ErrorCode,
        /// Details for the log file, not UI text.
        pub message: String,
        pub retryable: bool,
        /// The items to download for `ToolsMissing`, with the same ids as in the model list. Empty
        /// for other errors.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<crate::NeededItem>>", optional))]
        pub items: Vec<crate::NeededItem>,
        /// For `QueueLimit`, whose limit it is and how many songs; for `SongTooLong`, `max` is a
        /// number of minutes. Absent for other errors.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        pub limit: Option<Box<LimitHit>>,
        /// Every problem found, for `SkinCss`. Empty for other errors.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<crate::CssProblem>>", optional))]
        pub css: Vec<crate::CssProblem>,
        /// Which file inside the skin has a problem when importing it. Absent for other errors.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        pub file: Option<String>,
    }
}

impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        let retryable = matches!(
            code,
            ErrorCode::RateLimited
                | ErrorCode::Offline
                | ErrorCode::SourceUnavailable
                | ErrorCode::GpuOutOfMemory
                | ErrorCode::WorkerUnavailable
                | ErrorCode::FileHeld
                | ErrorCode::MusicServerOffline
        );
        Self {
            code,
            message: message.into(),
            retryable,
            items: vec![],
            limit: None,
            css: vec![],
            file: None,
        }
    }
}
impl ApiError {
    pub fn song_too_long(minutes: u32) -> Self {
        Self {
            limit: Some(Box::new(LimitHit { max: minutes, personal: false, name: None })),
            ..Self::new(ErrorCode::SongTooLong, format!("longer than {minutes} minutes"))
        }
    }
}
impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.code, self.message)
    }
}
impl std::error::Error for ApiError {}
