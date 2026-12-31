//! SQLite access. One connection for writing and several for reading; in WAL mode reads and writes
//! do not wait for each other.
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
/// Applied in order; only append, never modify released entries.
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
/* Songs a person may queue. NULL uses party.max_per_person, 0 is no limit. */
ALTER TABLE profiles ADD COLUMN queue_limit INTEGER;
"#,
    r#"
/* Whoever imported it has checked the title, artist and lyrics. Songs already in the library count as checked. */
ALTER TABLE songs ADD COLUMN confirmed INTEGER NOT NULL DEFAULT 1;
"#,
    r#"
/* Songs missing from the library when a backup was restored. When the song is added, its scores, favorites and playlists attach to it. */
CREATE TABLE missing_songs(id TEXT PRIMARY KEY, title TEXT NOT NULL, artist TEXT NOT NULL, platform TEXT, external_id TEXT) STRICT;
CREATE INDEX missing_songs_source ON missing_songs(platform, external_id);
"#,
    r#"
/* A guest added on the host for somebody in the room, without a sign-in of their own. */
ALTER TABLE profiles ADD COLUMN local_guest INTEGER NOT NULL DEFAULT 0;
"#,
    r#"
/* For a library on another computer. away: a song not downloaded here yet, with an index entry but no package. */
ALTER TABLE songs ADD COLUMN away INTEGER NOT NULL DEFAULT 0;
/* Every song of that library. local: the same song here. state: 0 not downloaded, 1 here, 2 deleted from the library.
   rev: the version here. latest: the version in the library. local_rev: the version here right after the download, to tell whether it was changed here.
   auto: 0 when the user deleted the files here, so that they are not downloaded again automatically. */
CREATE TABLE library_songs(
  id TEXT PRIMARY KEY, local TEXT, state INTEGER NOT NULL, rev TEXT NOT NULL DEFAULT '', latest TEXT NOT NULL, local_rev TEXT NOT NULL DEFAULT '',
  bytes REAL NOT NULL DEFAULT 0, auto INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE INDEX library_songs_local ON library_songs(local);
"#,
    r#"
/* Scores of the same performance share a take. voice: how the recording lines up with the song (VoiceMeta), empty for older recordings with the music mixed in. */
ALTER TABLE performances ADD COLUMN take TEXT;
ALTER TABLE performances ADD COLUMN voice TEXT;
CREATE INDEX performances_take ON performances(take) WHERE take IS NOT NULL;
"#,
    r#"
/* When the files here were last known to equal those of the library: after a download or after sending them. 0 means unknown, so they are not removed automatically. */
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
    // If the previous holder panicked, the transaction has been rolled back by the Drop of
    // Transaction, and the connection is still usable.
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
        catch_up(&writer)?;
        let readers = (0..READERS)
            .map(|_| {
                let c = open()?;
                c.execute_batch("PRAGMA query_only=ON;")?;
                Ok(Mutex::new(c))
            })
            .collect::<rusqlite::Result<_>>()?;
        Ok(Self(Arc::new(Inner { writer: Mutex::new(writer), readers, next: AtomicUsize::new(0) })))
    }
    /// Read-only query. Runs on a blocking thread without occupying the async threads.
    pub async fn read<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Connection) -> ApiResult<T> + Send + 'static,
    ) -> ApiResult<T> {
        let db = self.clone();
        tokio::task::spawn_blocking(move || db.read_sync(f)).await.map_err(AppError::internal)?
    }
    /// Write, with the whole block as one transaction: returning Err rolls everything back.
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
    anyhow::ensure!(
        have <= MIGRATIONS.len(),
        "the database (version {have}) was made by a newer KeyUp, update the program"
    );
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(have) {
        let tx = c.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}

/// Earlier versions did not count songs that were ended early as sung, though their scores were kept.
fn catch_up(c: &Connection) -> rusqlite::Result<usize> {
    c.execute(
        "UPDATE songs SET last_played_at=p.at FROM (SELECT song_id,MAX(sung_at) AS at FROM performances GROUP BY song_id) p
        WHERE p.song_id=songs.id AND p.at>COALESCE(songs.last_played_at,0)",
        [],
    )
}

pub fn meta_get(c: &Connection, key: &str) -> ApiResult<Option<String>> {
    use rusqlite::OptionalExtension;
    Ok(c.query_row("SELECT value FROM meta WHERE key=?1", [key], |r| r.get(0)).optional()?)
}
pub fn meta_set(c: &Connection, key: &str, value: &str) -> ApiResult<()> {
    c.execute("INSERT INTO meta(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [key, value])?;
    Ok(())
}
/// Converts a serde snake_case enum to a plain string, for converting to and from the database.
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
        // Give every required column a value without having to know which ones there are.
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
    #[test]
    fn songs_that_were_ended_early_get_the_time_of_their_last_score() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE songs(id TEXT,last_played_at REAL); CREATE TABLE performances(song_id TEXT,sung_at REAL);
            INSERT INTO songs VALUES('early',10),('first',NULL),('whole',30),('never',NULL);
            INSERT INTO performances VALUES('early',10),('early',20),('first',5),('whole',29),('gone',40);",
        )
        .unwrap();
        assert_eq!(catch_up(&c).unwrap(), 2);
        assert_eq!(catch_up(&c).unwrap(), 0);
        let times: Vec<Option<f64>> = c
            .prepare("SELECT last_played_at FROM songs")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(times, [Some(20.0), Some(5.0), Some(30.0), None]);
    }
}
