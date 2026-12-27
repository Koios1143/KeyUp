//! 連接 kara-pipeline、kara-media、kara-ml、kara-lyrics、kara-audio。
//! 任何一部分啟動失敗，伺服器仍可使用已有的曲庫，該功能則回傳明確錯誤。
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
        Err(e) => tracing::error!("匯入功能無法啟動：{e}"),
    }
    #[cfg(feature = "audio")]
    {
        s.audio = audio::Native::open(&settings.audio).await;
    }
    s
}
/// 混音不需要音訊裝置，示範模式與只在瀏覽器播放的主機也能用。
#[cfg(feature = "audio")]
pub fn takes(cfg: &ServerConfig, settings: &AppSettings) -> Arc<dyn Takes> {
    Arc::new(takes::Studio::new(cfg.data_dir.join("tools"), settings.import.proxy.clone()))
}
#[cfg(not(feature = "audio"))]
pub fn takes(_: &ServerConfig, _: &AppSettings) -> Arc<dyn Takes> {
    Arc::new(Unavailable::default())
}
