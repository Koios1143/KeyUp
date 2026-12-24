//! 連接 kara-pipeline、kara-media、kara-ml、kara-lyrics、kara-audio。
//! 任何一部分啟動失敗，伺服器仍可使用已有的曲庫，該功能則回傳明確錯誤。
#[cfg(feature = "audio")]
mod audio;
mod downloads;
mod imports;
mod lyrics;

pub use imports::LazyArchives;
use crate::{config::ServerConfig, services::*};
use kara_core::AppSettings;
use std::sync::Arc;

pub async fn connect(cfg: &ServerConfig, settings: &AppSettings) -> Services {
    let none = Arc::new(Unavailable::default());
    let mut s = Services { imports: none.clone(), search: none.clone(), models: none.clone(), audio: none.clone(), archives: none, lyrics: Arc::new(lyrics::Exporter) };
    match imports::Importer::open(cfg, settings).await {
        Ok(i) => { s.imports = i.clone(); s.search = i.clone(); s.archives = i.clone(); s.models = i; }
        Err(e) => tracing::error!("匯入功能無法啟動：{e}"),
    }
    #[cfg(feature = "audio")]
    { s.audio = audio::Native::open(&settings.audio).await; }
    s
}
