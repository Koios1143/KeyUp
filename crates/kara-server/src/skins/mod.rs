//! Skin storage. Each skin has a folder `skins/<id>/`, `skin.json` describes it, and the other
//! files are in fixed locations.
pub mod css;
pub mod pack;
pub mod sound;

use crate::{
    error::{ApiResult, AppError},
    state::App,
    util::{new_id, now_ms, write_atomic},
};
use kara_core::*;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

pub const MAX_SKINS: usize = 50;

pub struct Store {
    dir: PathBuf,
    items: Mutex<Vec<Skin>>,
    /** Only one change at a time */
    pub gate: tokio::sync::Mutex<()>,
}
impl Store {
    /// Folders that cannot be read are left in place and logged; unfinished temporary folders are
    /// deleted.
    pub fn open(data: &Path) -> Self {
        let dir = data.join("skins");
        let mut items: Vec<Skin> = vec![];
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.starts_with('.') {
                let _ = std::fs::remove_dir_all(e.path());
                continue;
            }
            match crate::library::read_json::<Skin>(&e.path().join(pack::INFO)) {
                Ok(Some(mut s)) if s.id == n => {
                    // If saving was interrupted, the files and the description may not match.
                    s.files.retain(|f| {
                        pack::slot(&f.path).is_some() && e.path().join(&f.path).is_file()
                    });
                    s.css = e.path().join(pack::STYLE).is_file();
                    items.push(s);
                }
                Ok(_) => {}
                Err(x) => tracing::error!("read skin {n}: {x}"),
            }
        }
        items.sort_by(|a, b| a.id.cmp(&b.id));
        Self { dir, items: Mutex::new(items), gate: Default::default() }
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Skin>> {
        self.items.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn list(&self) -> Vec<Skin> {
        self.lock().clone()
    }
    pub fn get(&self, id: &str) -> ApiResult<Skin> {
        self.lock().iter().find(|s| s.id == id).cloned().ok_or_else(|| AppError::not_found("skin"))
    }
    pub fn folder(&self, id: &str) -> PathBuf {
        self.dir.join(id)
    }
    pub fn room(&self) -> ApiResult<()> {
        if self.lock().len() < MAX_SKINS {
            Ok(())
        } else {
            Err(AppError::new(ErrorCode::SkinLimit, "at most 50 skins"))
        }
    }

    /// Save the description and assign a new `rev`, so screens reread the files.
    pub fn put(&self, mut s: Skin) -> ApiResult<Skin> {
        s.bytes = s.files.iter().map(|f| f.bytes).sum::<f64>()
            + if s.css {
                std::fs::metadata(self.folder(&s.id).join(pack::STYLE))
                    .map_or(0.0, |m| m.len() as f64)
            } else {
                0.0
            };
        s.rev = crate::util::hex(&crate::util::random_bytes::<6>());
        s.updated_at = now_ms();
        write_atomic(&self.folder(&s.id).join(pack::INFO), &serde_json::to_vec_pretty(&s)?)?;
        let mut g = self.lock();
        match g.iter_mut().find(|x| x.id == s.id) {
            Some(x) => *x = s.clone(),
            None => g.push(s.clone()),
        }
        Ok(s)
    }
    /// Unpack a `.kuskin`. It goes into a temporary folder first and is renamed only when
    /// everything succeeds.
    pub fn import(&self, from: &Path) -> ApiResult<Skin> {
        self.room()?;
        let id = new_id();
        let tmp = self.dir.join(format!(".{id}"));
        std::fs::create_dir_all(&tmp)?;
        let r = (|| {
            let u = pack::unpack(std::io::BufReader::new(std::fs::File::open(from)?), &tmp)?;
            std::fs::rename(&tmp, self.folder(&id))?;
            self.put(Skin {
                id: id.clone(),
                name: u.name,
                author: u.author,
                version: u.version,
                theme: u.theme,
                files: u.files,
                css: u.css,
                bytes: 0.0,
                rev: String::new(),
                updated_at: 0.0,
            })
        })();
        if r.is_err() {
            let _ = std::fs::remove_dir_all(&tmp);
            let _ = std::fs::remove_dir_all(self.folder(&id));
        }
        r
    }
    pub fn remove(&self, id: &str) -> ApiResult<PathBuf> {
        let mut g = self.lock();
        let i = g.iter().position(|s| s.id == id).ok_or_else(|| AppError::not_found("skin"))?;
        g.remove(i);
        drop(g);
        // Rename first, so it no longer appears in the list even if deletion does not finish.
        let gone = self.dir.join(format!(".{id}"));
        Ok(if std::fs::rename(self.folder(id), &gone).is_ok() {
            gone
        } else {
            let _ = std::fs::remove_file(self.folder(id).join(pack::INFO));
            self.folder(id)
        })
    }
}
impl App {
    pub fn skin_list(&self) -> Skins {
        Skins { active: self.settings().skin.clone(), items: self.skins.list() }
    }
    pub fn skins_changed(&self) {
        self.rooms.broadcast(&ServerMessage::SkinsChanged, false);
    }
}

/// Which parts this skin has.
pub fn parts(s: &Skin) -> Vec<SkinPart> {
    let has = |f: &dyn Fn(&str) -> bool| s.files.iter().any(|x| f(&pack::stem(&x.path)));
    let t = &s.theme;
    [
        (SkinPart::Ranks, has(&|p| p.starts_with("ranks/"))),
        (SkinPart::Judges, has(&|p| p.starts_with("judges/"))),
        (
            SkinPart::StageBackgrounds,
            has(&|p| p.starts_with("backgrounds/") && p != "backgrounds/songs"),
        ),
        (SkinPart::ListBackground, has(&|p| p == "backgrounds/songs")),
        (SkinPart::LyricFont, t.font.is_some() || has(&|p| p == "fonts/lyrics")),
        (SkinPart::Sounds, has(&|p| p.starts_with("sounds/"))),
        (
            SkinPart::Colors,
            t.colors.is_some()
                || t.radius_px.is_some()
                || t.glass_opacity.is_some()
                || t.glass_blur_px.is_some(),
        ),
        (SkinPart::SongRow, t.song_row.is_some()),
        (SkinPart::Lyrics, t.lyrics != SkinLyrics::default()),
        (SkinPart::Pitch, t.pitch != SkinPitch::default()),
        (SkinPart::Css, s.css),
    ]
    .into_iter()
    .filter(|x| x.1)
    .map(|x| x.0)
    .collect()
}
