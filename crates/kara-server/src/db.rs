//! SQLite 存取。寫入用一條連線，讀取用數條；WAL 模式下讀寫互不等待。
use crate::error::{ApiResult, AppError};
use rusqlite::Connection;
use std::{
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

const READERS: usize = 4;
/// 依序套用；只能往後加，不能修改已發布的項目。
const MIGRATIONS: &[&str] = &[
    r#"
CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
CREATE TABLE songs(
  id TEXT PRIMARY KEY, json TEXT NOT NULL, lang TEXT NOT NULL, difficulty REAL,
  added_at REAL NOT NULL, added_by TEXT, play_count INTEGER NOT NULL DEFAULT 0, last_played_at REAL,
  needs_review INTEGER NOT NULL DEFAULT 0, sort_title TEXT NOT NULL, sort_artist TEXT NOT NULL,
  f_title TEXT NOT NULL, f_artist TEXT NOT NULL, f_extra TEXT NOT NULL, f_reading TEXT NOT NULL, f_initials TEXT NOT NULL
) STRICT;
CREATE INDEX songs_added ON songs(added_at DESC);
CREATE INDEX songs_played ON songs(play_count DESC);
CREATE INDEX songs_title ON songs(sort_title);
CREATE TABLE profiles(
  id TEXT PRIMARY KEY, name TEXT NOT NULL, role TEXT NOT NULL, pin_hash TEXT, avatar TEXT, banner TEXT,
  bio TEXT NOT NULL DEFAULT '', title TEXT, card TEXT NOT NULL, singer TEXT NOT NULL, ui TEXT,
  xp REAL NOT NULL DEFAULT 0, level INTEGER NOT NULL DEFAULT 1, created_at REAL NOT NULL, last_seen_at REAL
) STRICT;
CREATE TABLE sessions(
  token_hash TEXT PRIMARY KEY, profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
  created_at REAL NOT NULL, last_used_at REAL NOT NULL, expires_at REAL NOT NULL
) STRICT;
CREATE INDEX sessions_profile ON sessions(profile_id);
CREATE TABLE favorites(
  profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE, song_id TEXT NOT NULL, created_at REAL NOT NULL,
  PRIMARY KEY(profile_id, song_id)
) STRICT;
CREATE TABLE performances(
  id TEXT PRIMARY KEY, song_id TEXT NOT NULL, profile_id TEXT REFERENCES profiles(id) ON DELETE SET NULL,
  json TEXT NOT NULL, total REAL, coverage REAL NOT NULL DEFAULT 0, sung_ms REAL NOT NULL DEFAULT 0,
  xp REAL NOT NULL DEFAULT 0, room_id TEXT, sung_at REAL NOT NULL, facts TEXT NOT NULL,
  trace BLOB, pitch_hist BLOB, recording TEXT
) STRICT;
CREATE INDEX performances_profile ON performances(profile_id, sung_at DESC);
CREATE INDEX performances_song ON performances(song_id, total DESC);
CREATE TABLE badges(
  profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE, badge_id TEXT NOT NULL, earned_at REAL NOT NULL,
  PRIMARY KEY(profile_id, badge_id)
) STRICT;
CREATE TABLE rooms(
  id TEXT PRIMARY KEY, code TEXT NOT NULL UNIQUE, json TEXT NOT NULL, creator TEXT, is_local INTEGER NOT NULL DEFAULT 0, updated_at REAL NOT NULL
) STRICT;
"#,
    r#"
ALTER TABLE songs ADD COLUMN temporary INTEGER NOT NULL DEFAULT 0;
CREATE TABLE playlists(
  id TEXT PRIMARY KEY, name TEXT NOT NULL, owner TEXT REFERENCES profiles(id) ON DELETE SET NULL,
  shared INTEGER NOT NULL DEFAULT 0, collaborative INTEGER NOT NULL DEFAULT 0, created_at REAL NOT NULL, updated_at REAL NOT NULL
) STRICT;
CREATE TABLE playlist_items(
  id TEXT PRIMARY KEY, playlist_id TEXT NOT NULL REFERENCES playlists(id) ON DELETE CASCADE, pos INTEGER NOT NULL,
  song_id TEXT, job_id TEXT, job TEXT, key INTEGER, added_by TEXT, added_at REAL NOT NULL
) STRICT;
CREATE INDEX playlist_items_list ON playlist_items(playlist_id, pos);
CREATE INDEX playlist_items_song ON playlist_items(song_id);
CREATE INDEX playlist_items_job ON playlist_items(job_id) WHERE job_id IS NOT NULL;
"#,
    r#"
CREATE TABLE compute_clients(
  id TEXT PRIMARY KEY, name TEXT NOT NULL, token_hash TEXT NOT NULL UNIQUE, created_at REAL NOT NULL, last_seen_at REAL
) STRICT;
CREATE TABLE compute_jobs(
  id TEXT NOT NULL, client TEXT NOT NULL REFERENCES compute_clients(id) ON DELETE CASCADE, key TEXT NOT NULL, upload TEXT,
  created_at REAL NOT NULL, finished_at REAL, PRIMARY KEY(client, key)
) STRICT;
CREATE INDEX compute_jobs_id ON compute_jobs(id);
CREATE TABLE compute_work(id TEXT PRIMARY KEY, json TEXT NOT NULL) STRICT;
"#,
    r#"
CREATE TABLE api_tokens(
  id TEXT PRIMARY KEY, profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE, name TEXT NOT NULL, scope TEXT NOT NULL,
  token_hash TEXT NOT NULL UNIQUE, created_at REAL NOT NULL, last_used_at REAL, expires_at REAL
) STRICT;
"#,
    r#"
ALTER TABLE profiles ADD COLUMN pending INTEGER NOT NULL DEFAULT 0;
ALTER TABLE profiles ADD COLUMN pin_long INTEGER NOT NULL DEFAULT 0;
ALTER TABLE profiles ADD COLUMN failed_count INTEGER NOT NULL DEFAULT 0;
ALTER TABLE profiles ADD COLUMN failed_at REAL;
CREATE TABLE pin_locks(
  profile_id TEXT PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE, tries INTEGER NOT NULL, last_at REAL NOT NULL, until REAL NOT NULL
) STRICT;
CREATE TABLE devices(
  profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE, hash TEXT NOT NULL, last_used_at REAL NOT NULL, PRIMARY KEY(profile_id, hash)
) STRICT;
"#,
    r#"
DROP TABLE pin_locks;
CREATE TABLE pin_locks(
  profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE, place TEXT NOT NULL,
  tries INTEGER NOT NULL, last_at REAL NOT NULL, until REAL NOT NULL, PRIMARY KEY(profile_id, place)
) STRICT;
CREATE TABLE visitors(hash TEXT PRIMARY KEY, last_used_at REAL NOT NULL) STRICT;
"#,
    r#"
/* 每人最多點幾首。空白用 party.max_per_person，0 是不限。 */
ALTER TABLE profiles ADD COLUMN queue_limit INTEGER;
"#,
    r#"
/* 匯入的人核對過歌名、歌手與歌詞。原本就在曲庫裡的歌都算核對過。 */
ALTER TABLE songs ADD COLUMN confirmed INTEGER NOT NULL DEFAULT 1;
"#,
    r#"
/* 還原備份時還不在曲庫的歌。同一首歌加入時，成績、最愛與歌單接到它。 */
CREATE TABLE missing_songs(id TEXT PRIMARY KEY, title TEXT NOT NULL, artist TEXT NOT NULL, platform TEXT, external_id TEXT) STRICT;
CREATE INDEX missing_songs_source ON missing_songs(platform, external_id);
"#,
    r#"
/* 在主機上替現場的人加入的訪客，自己沒有登入。 */
ALTER TABLE profiles ADD COLUMN local_guest INTEGER NOT NULL DEFAULT 0;
"#,
    r#"
/* 歌曲庫在另一台時。away：這台還沒下載的歌，只有索引，沒有歌曲包。 */
ALTER TABLE songs ADD COLUMN away INTEGER NOT NULL DEFAULT 0;
/* 歌曲庫裡的每一首歌。local：這台的同一首歌。state：0 還沒下載、1 已在這台、2 歌曲庫已經刪除。rev：這台有的版本；latest：歌曲庫目前的版本；local_rev：下載當時這台的版本，用來判斷有沒有在這台改過。auto：0 代表使用者刪除過這台的檔案，不自動下載。 */
CREATE TABLE library_songs(
  id TEXT PRIMARY KEY, local TEXT, state INTEGER NOT NULL, rev TEXT NOT NULL DEFAULT '', latest TEXT NOT NULL, local_rev TEXT NOT NULL DEFAULT '',
  bytes REAL NOT NULL DEFAULT 0, auto INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE INDEX library_songs_local ON library_songs(local);
"#,
    r#"
/* 同一次演唱的成績 take 相同。voice：錄音怎麼和歌曲對齊（VoiceMeta）；空白是較早的錄音，伴奏已經混在裡面。 */
ALTER TABLE performances ADD COLUMN take TEXT;
ALTER TABLE performances ADD COLUMN voice TEXT;
CREATE INDEX performances_take ON performances(take) WHERE take IS NOT NULL;
"#,
    r#"
/* 這台的檔案什麼時候確定和歌曲庫的那一份相同：下載完成，或送過去之後。0 是還沒確定，不會自動清理。 */
ALTER TABLE library_songs ADD COLUMN got_at REAL NOT NULL DEFAULT 0;
"#,
];

#[derive(Clone)]
pub struct Db(Arc<Inner>);
struct Inner {
    writer: Mutex<Connection>,
    readers: Vec<Mutex<Connection>>,
    next: AtomicUsize,
}

fn lock(m: &Mutex<Connection>) -> MutexGuard<'_, Connection> {
    // 前一個持有者若 panic，交易已隨 Transaction 的 Drop 回復，連線仍可用。
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Db {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let open = || -> rusqlite::Result<Connection> {
            let c = Connection::open(path)?;
            c.busy_timeout(Duration::from_secs(10))?;
            c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA cache_size=-16000; PRAGMA trusted_schema=OFF;")?;
            use rusqlite::functions::FunctionFlags as F;
            c.create_scalar_function("zhuyin", 2, F::SQLITE_UTF8 | F::SQLITE_DETERMINISTIC, |x| {
                Ok(crate::search::zhuyin(x.get_raw(0).as_str()?, x.get_raw(1).as_str()?))
            })?;
            Ok(c)
        };
        let mut writer = open()?;
        migrate(&mut writer)?;
        let readers = (0..READERS)
            .map(|_| {
                let c = open()?;
                c.execute_batch("PRAGMA query_only=ON;")?;
                Ok(Mutex::new(c))
            })
            .collect::<rusqlite::Result<_>>()?;
        Ok(Self(Arc::new(Inner { writer: Mutex::new(writer), readers, next: AtomicUsize::new(0) })))
    }
    /// 唯讀查詢。在阻塞執行緒上跑，不佔用非同步執行緒。
    pub async fn read<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Connection) -> ApiResult<T> + Send + 'static,
    ) -> ApiResult<T> {
        let db = self.clone();
        tokio::task::spawn_blocking(move || db.read_sync(f)).await.map_err(AppError::internal)?
    }
    /// 寫入，整段是一個交易：回傳 Err 就全部回復。
    pub async fn write<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Connection) -> ApiResult<T> + Send + 'static,
    ) -> ApiResult<T> {
        let db = self.clone();
        tokio::task::spawn_blocking(move || db.write_sync(f)).await.map_err(AppError::internal)?
    }
    pub fn read_sync<T>(&self, f: impl FnOnce(&Connection) -> ApiResult<T>) -> ApiResult<T> {
        let start = self.0.next.fetch_add(1, Ordering::Relaxed);
        for i in 0..READERS {
            if let Ok(c) = self.0.readers[(start + i) % READERS].try_lock() {
                return f(&c);
            }
        }
        f(&lock(&self.0.readers[start % READERS]))
    }
    pub fn write_sync<T>(&self, f: impl FnOnce(&Connection) -> ApiResult<T>) -> ApiResult<T> {
        let mut c = lock(&self.0.writer);
        let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }
}

fn migrate(c: &mut Connection) -> anyhow::Result<()> {
    let have: usize = c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    anyhow::ensure!(have <= MIGRATIONS.len(), "資料庫版本 {have} 比這個程式新，請更新程式");
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(have) {
        let tx = c.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}

pub fn meta_get(c: &Connection, key: &str) -> ApiResult<Option<String>> {
    use rusqlite::OptionalExtension;
    Ok(c.query_row("SELECT value FROM meta WHERE key=?1", [key], |r| r.get(0)).optional()?)
}
pub fn meta_set(c: &Connection, key: &str, value: &str) -> ApiResult<()> {
    c.execute("INSERT INTO meta(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [key, value])?;
    Ok(())
}
/// 把 serde 的 snake_case 列舉轉成純字串，與資料庫互轉。
pub fn enum_str<T: serde::Serialize>(v: &T) -> String {
    match serde_json::to_value(v) {
        Ok(serde_json::Value::String(s)) => s,
        _ => String::new(),
    }
}
pub fn enum_parse<T: serde::de::DeserializeOwned>(s: &str) -> Option<T> {
    serde_json::from_value(serde_json::Value::String(s.into())).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn songs_from_before_the_confirmation_count_as_confirmed() {
        let at = MIGRATIONS.iter().position(|m| m.contains("songs ADD COLUMN confirmed")).unwrap();
        let mut c = Connection::open_in_memory().unwrap();
        for m in &MIGRATIONS[..at] {
            c.execute_batch(m).unwrap();
        }
        c.pragma_update(None, "user_version", at as i64).unwrap();
        // 每個必填欄位都給一個值，不必知道有哪些。
        let need: Vec<(String, String)> = c.prepare("SELECT name,type FROM pragma_table_info('songs') WHERE \"notnull\"=1 AND dflt_value IS NULL").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect();
        let (names, values): (Vec<_>, Vec<_>) =
            need.into_iter().map(|(n, t)| (n, if t == "TEXT" { "'x'" } else { "1" })).unzip();
        c.execute(
            &format!("INSERT INTO songs({}) VALUES({})", names.join(","), values.join(",")),
            [],
        )
        .unwrap();
        migrate(&mut c).unwrap();
        assert!(c.query_row("SELECT confirmed FROM songs", [], |r| r.get::<_, bool>(0)).unwrap());
    }
}
