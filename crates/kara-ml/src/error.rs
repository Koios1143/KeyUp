use kara_core::{ApiError, ErrorCode};

pub type Result<T, E = MlError> = std::result::Result<T, E>;

/// Every variant maps to one stable [`ErrorCode`]; the message is for logs only.
#[derive(Debug, Clone, thiserror::Error)]
pub enum MlError {
    #[error("cancelled")]
    Cancelled,
    #[error("GPU out of memory: {0}")]
    OutOfMemory(String),
    #[error("model missing: {0}")]
    ModelMissing(String),
    #[error("model failed: {0}")]
    ModelFailed(String),
    /// The Python worker cannot be installed, started or kept alive.
    #[error("worker unavailable: {0}")]
    Worker(String),
    /// Its Python environment is damaged, so it has to be installed again.
    #[error("the Python environment is damaged: {0}")]
    Environment(String),
    /// Another program, usually a virus scanner, kept a new file.
    #[error("file in use: {0}")]
    Held(String),
    #[error("not supported by this engine: {0}")]
    Unsupported(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("disk full: {0}")]
    DiskFull(String),
    #[error("network: {0}")]
    Offline(String),
    #[error("timed out: {0}")]
    Timeout(String),
    #[error("{0}")]
    Internal(String),
}

impl MlError {
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::Cancelled => ErrorCode::Cancelled,
            Self::OutOfMemory(_) => ErrorCode::GpuOutOfMemory,
            Self::ModelMissing(_) => ErrorCode::ModelMissing,
            Self::ModelFailed(_) => ErrorCode::ModelFailed,
            Self::Worker(_) | Self::Environment(_) | Self::Timeout(_) => {
                ErrorCode::WorkerUnavailable
            }
            Self::Held(_) => ErrorCode::FileHeld,
            Self::Unsupported(_) => ErrorCode::FeatureDisabled,
            Self::InvalidInput(_) => ErrorCode::InvalidInput,
            Self::DiskFull(_) => ErrorCode::DiskFull,
            Self::Offline(_) => ErrorCode::Offline,
            Self::Internal(_) => ErrorCode::Internal,
        }
    }
    /// True when another engine may still succeed at the same task.
    pub fn allows_fallback(&self) -> bool {
        !matches!(self, Self::Cancelled | Self::InvalidInput(_) | Self::DiskFull(_))
    }
    /// Error codes sent by the worker over JSON lines.
    pub fn from_wire(code: &str, message: String) -> Self {
        match code {
            "gpu_out_of_memory" => Self::OutOfMemory(message),
            "model_missing" => Self::ModelMissing(message),
            "cancelled" => Self::Cancelled,
            "invalid_input" | "not_found" | "unsupported_format" => Self::InvalidInput(message),
            "feature_disabled" => Self::Unsupported(message),
            "disk_full" => Self::DiskFull(message),
            "offline" => Self::Offline(message),
            "worker_unavailable" => Self::Worker(message),
            // Not an ErrorCode: packages of the worker are missing or do not load.
            "environment_broken" => Self::Environment(message),
            "internal" => Self::Internal(message),
            _ => Self::ModelFailed(format!("{code}: {message}")),
        }
    }
}

impl From<MlError> for ApiError {
    fn from(e: MlError) -> Self {
        ApiError::new(e.code(), e.to_string())
    }
}

impl From<kara_core::held::Stuck> for MlError {
    fn from(s: kara_core::held::Stuck) -> Self {
        use kara_core::held::Stuck;
        match s {
            Stuck::Cancelled => Self::Cancelled,
            Stuck::Held(e) => Self::Held(e.to_string()),
            Stuck::Io(e) => e.into(),
        }
    }
}
impl From<std::io::Error> for MlError {
    fn from(e: std::io::Error) -> Self {
        if is_disk_full(&e) {
            Self::DiskFull(e.to_string())
        } else {
            Self::Internal(format!("io: {e}"))
        }
    }
}
impl From<reqwest::Error> for MlError {
    // `without_url`: mirror URLs may contain credentials.
    fn from(e: reqwest::Error) -> Self {
        Self::Offline(e.without_url().to_string())
    }
}

/// ENOSPC, ERROR_DISK_FULL (112) and ERROR_HANDLE_DISK_FULL (39).
pub fn is_disk_full(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::StorageFull
        || matches!((cfg!(windows), e.raw_os_error()), (true, Some(112 | 39)) | (false, Some(28)))
}
