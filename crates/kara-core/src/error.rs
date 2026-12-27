model! {
    /// 穩定的錯誤代碼。介面依代碼顯示翻譯後的文字，不直接顯示 message。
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
        /// 房間數量已達上限。
        RoomLimit,
        /// 被主持人移出房間，暫時不能再加入。
        RemovedFromRoom,
        /// 房間已經關閉。
        RoomClosed,
        /// 需要正確的房號。
        RoomCodeRequired,
        /// 帳號還在等房主核准。
        ApprovalPending,
        /// 其他裝置能連線時，擁有者的 PIN 至少 6 個字。
        PinTooShort,
        /// 同一個網路位址或帳號開啟的連線太多。
        TooManyConnections,
        /// 這個人的上傳總量已達上限。
        UploadQuota,
        /// 單一檔案超過大小上限。
        FileTooLarge,
        /// 歌曲超過派對規則的長度上限，幾分鐘在 [`ApiError::limit`]。
        SongTooLong,
        /// 輪播背景的檔案數已達上限。
        BackgroundLimit,
        /// skin 檔案壞掉、不完整，或裡面有不接受的檔案。
        SkinInvalid,
        /// skin 是較新版本的程式做的。
        SkinNewer,
        /// `style.css` 有不接受的寫法，在 [`ApiError::css`]。
        SkinCss,
        /// skin 的數量、檔案數或大小已達上限。
        SkinLimit,
        /// 音效太長，或讀不出來。
        SkinSound,
        /// 需要先下載工具，使用者還沒同意。項目在 [`ApiError::items`]。
        ToolsMissing,
        /// 剛下載的檔案一直被其他程式占用，通常是防毒軟體正在檢查。下載的檔案會留著。
        FileHeld,
    }
}

model! {
    /// 待唱上限：`max` 首；`SongTooLong` 時是幾分鐘。`personal` 是房主替這個帳號另外設定的，否則是所有人的規則。
    pub struct LimitHit {
        pub max: u32,
        pub personal: bool,
        pub name: Option<String>,
    }
}

model! {
    /// REST 錯誤回應與 WebSocket 錯誤共用。
    pub struct ApiError {
        pub code: ErrorCode,
        /// 給記錄檔看的細節，不是介面文案。
        pub message: String,
        pub retryable: bool,
        /// `ToolsMissing` 時要下載的項目，和模型清單的 id 相同。其他錯誤是空的。
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<crate::NeededItem>>", optional))]
        pub items: Vec<crate::NeededItem>,
        /// `QueueLimit` 時是誰的上限、幾首；`SongTooLong` 時 `max` 是幾分鐘。其他錯誤沒有。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        pub limit: Option<Box<LimitHit>>,
        /// `SkinCss` 時的每一處問題。其他錯誤是空的。
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<crate::CssProblem>>", optional))]
        pub css: Vec<crate::CssProblem>,
        /// 匯入 skin 時，裡面的哪個檔案有問題。其他錯誤沒有。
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
