use kara_core::{ApiError, ErrorCode};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, thiserror::Error)]
pub enum Error {
    #[error("no such audio device: {0}")]
    DeviceNotFound(String),
    #[error("audio device unavailable: {0}")]
    DeviceUnavailable(String),
    #[error("{path}: {reason}")]
    Decode { path: String, reason: String },
    #[error("song has no playable stem")]
    NoStems,
    #[error("no song loaded")]
    NoSong,
    #[error("calibration failed: {0}")]
    Calibration(String),
    #[error("recording failed: {0}")]
    Recording(String),
    #[error("cannot write {path}: {reason}")]
    Write { path: String, reason: String },
    #[error("cancelled")]
    Cancelled,
    #[error("invalid input: {0}")]
    Invalid(String),
    #[error("no more than {0} microphones")]
    TooManyMics(usize),
    #[error("audio engine is not running")]
    Stopped,
}

impl From<Error> for ApiError {
    fn from(e: Error) -> Self {
        let code = match &e {
            Error::DeviceNotFound(_) | Error::DeviceUnavailable(_) | Error::Calibration(_) => {
                ErrorCode::AudioDeviceUnavailable
            }
            Error::Decode { .. } => ErrorCode::UnsupportedFormat,
            Error::NoStems | Error::NoSong => ErrorCode::NotFound,
            Error::Invalid(_) => ErrorCode::InvalidInput,
            Error::TooManyMics(_) => ErrorCode::Conflict,
            Error::Cancelled => ErrorCode::Cancelled,
            Error::Write { .. } | Error::Recording(_) | Error::Stopped => ErrorCode::Internal,
        };
        ApiError::new(code, e.to_string())
    }
}
