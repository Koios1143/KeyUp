use crate::{MlError, Result, TaskCtx};
use async_trait::async_trait;
use std::path::PathBuf;

/// Finds external programs, installing them if the implementation can.
#[async_trait]
pub trait ToolProvider: Send + Sync {
    async fn uv(&self, ctx: &TaskCtx) -> Result<PathBuf>;
    async fn ffmpeg(&self, ctx: &TaskCtx) -> Result<PathBuf>;
}

/// Fixed paths, otherwise `PATH`. Installs nothing.
#[derive(Debug, Clone, Default)]
pub struct StaticTools {
    pub uv: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
}

#[async_trait]
impl ToolProvider for StaticTools {
    async fn uv(&self, _: &TaskCtx) -> Result<PathBuf> {
        find(&self.uv, "uv")
    }
    async fn ffmpeg(&self, _: &TaskCtx) -> Result<PathBuf> {
        find(&self.ffmpeg, "ffmpeg")
    }
}
fn find(fixed: &Option<PathBuf>, name: &str) -> Result<PathBuf> {
    if let Some(p) = fixed {
        return Ok(p.clone());
    }
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    std::env::var_os("PATH")
        .and_then(|p| std::env::split_paths(&p).map(|d| d.join(&file)).find(|p| p.is_file()))
        .ok_or_else(|| MlError::Worker(format!("{name} is not installed")))
}
