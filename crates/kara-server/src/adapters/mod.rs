//! Connects kara-pipeline, kara-media, kara-ml, kara-lyrics and kara-audio. If any part fails to
//! start, the server still serves the existing library, and that feature returns a clear error.
#[cfg(feature = "audio")]
mod audio;
mod downloads;
mod imports;
mod link;
mod lyrics;
#[cfg(feature = "audio")]
mod takes;

use crate::{config::ServerConfig, services::*};
pub use imports::LazyArchives;
use kara_core::AppSettings;
pub use link::Cloudflared;
use std::sync::Arc;

pub async fn connect(cfg: &ServerConfig, settings: &AppSettings) -> Services {
    let none = Arc::new(Unavailable::default());
    let mut s = Services {
        link: Arc::new(Cloudflared::new(&cfg.data_dir, none.clone())),
        imports: none.clone(),
        search: none.clone(),
        models: none.clone(),
        audio: none.clone(),
        archives: none,
        takes: takes(cfg, settings),
        lyrics: Arc::new(lyrics::Exporter),
    };
    match imports::Importer::open(cfg, settings).await {
        Ok(i) => {
            s.imports = i.clone();
            s.search = i.clone();
            s.archives = i.clone();
            s.link = Arc::new(Cloudflared::new(&cfg.data_dir, i.clone()));
            s.models = i;
        }
        Err(e) => tracing::error!("cannot start imports: {e}"),
    }
    #[cfg(feature = "audio")]
    {
        s.audio = audio::Native::open(&settings.audio).await;
    }
    s
}
/// Mixing needs no audio device, so it also works in demo mode and on hosts that only play in the
/// browser.
#[cfg(feature = "audio")]
pub fn takes(cfg: &ServerConfig, settings: &AppSettings) -> Arc<dyn Takes> {
    Arc::new(takes::Studio::new(cfg.data_dir.join("tools"), settings.import.proxy.clone()))
}
#[cfg(not(feature = "audio"))]
pub fn takes(_: &ServerConfig, _: &AppSettings) -> Arc<dyn Takes> {
    Arc::new(Unavailable::default())
}
