//! 帳號、頭像、成績、最愛、歌單與設定的備份。歌曲另有 `.kara`。
//!
//! 檔案是 gzip 壓縮的 JSON Lines：第一行是檔頭，接著依固定順序每行一筆，最後一行記錄筆數。
//! 逐行讀寫，所以再大的檔案也不會整份放進記憶體。格式與取捨見 docs/CONTRACTS.md「Backup and restore」。
//!
//! 檔案內容一律不信任：先整份檢查，再於同一個交易裡套用，任何錯誤都全部回復。預覽就是真的套用一次再回復，數字因此不會不準。
use crate::{
    badges,
    db::{enum_parse, enum_str},
    error::{ApiResult, AppError},
    images, library,
    performances::{self, Facts, level_of},
    playlists, profiles, settings,
    util::{clean_text, hex, is_color, is_id, new_id, now_ms, random_bytes},
};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use flate2::{Compression, bufread::GzDecoder, write::GzEncoder};
use kara_core::*;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs::File,
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
};

/// 檔案格式。只新增欄位時不用加一，讀取時會忽略不認得的欄位。
pub const FORMAT: u64 = 1;
/// 寫在檔案裡的產品代號，不隨顯示名稱改變。
const PRODUCT: &str = "keyup";
pub const EXTENSION: &str = "karabackup";

/// 上傳檔的上限。
pub const MAX_FILE: u64 = 1 << 30;
/// 解壓縮後的上限。gzip 對重複內容可以壓到千分之一，所以要另外限制。
const MAX_TEXT: u64 = 2 << 30;
/// 最長的一行是整張橫幅，或一首很長的歌的成績。
const MAX_LINE: usize = 8 << 20;
const MAX_ACCOUNTS: usize = 5000;
const MAX_PERFORMANCES: u64 = 500_000;
const MAX_LISTS: u64 = 50_000;
const MAX_SONGS: usize = 200_000;
const MAX_FAVORITES: usize = 50_000;
/// 音高軌跡合計最多放這麼多，新的優先，檔案才不會超過自己的上限。其餘成績沒有軌跡，分數不受影響。
const TRACES: usize = 512 << 20;

fn damaged(m: impl std::fmt::Display) -> AppError {
    AppError::invalid(format!("damaged backup: {m}"))
}

// ---- 格式 ----
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Header {
    /// 寫出這個檔案的程式版本。
    #[serde(default)]
    pub app: String,
    #[serde(default)]
    pub created_at: f64,
    /// 留在這台電腦上的自動備份，含 PIN 的雜湊。
    #[serde(default)]
    pub private: bool,
}
#[derive(Serialize, Deserialize)]
struct SongRef {
    id: Id,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    platform: Option<String>,
    #[serde(default)]
    external_id: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
struct SavedPin {
    hash: String,
    long: bool,
}
#[derive(Serialize, Deserialize)]
struct Account {
    id: Id,
    name: String,
    role: Role,
    #[serde(default)]
    pending: bool,
    #[serde(default)]
    had_pin: bool,
    /// 只出現在留在本機的備份。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pin: Option<SavedPin>,
    /// 內建頭像。上傳的圖片是另一筆 `image`。
    #[serde(default)]
    avatar: Option<String>,
    #[serde(default)]
    bio: String,
    #[serde(default)]
    title: Option<Id>,
    #[serde(default)]
    card: Value,
    #[serde(default)]
    singer: Value,
    #[serde(default)]
    ui: Value,
    #[serde(default)]
    xp: f64,
    #[serde(default)]
    queue_limit: Option<u32>,
    #[serde(default)]
    created_at: f64,
    #[serde(default)]
    favorites: Vec<(Id, f64)>,
    #[serde(default)]
    badges: Vec<(Id, f64)>,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Avatar,
    Banner,
}
impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Avatar => "avatar",
            Self::Banner => "banner",
        }
    }
    fn size(self) -> (u32, u32) {
        match self {
            Self::Avatar => (512, 512),
            Self::Banner => (1500, 500),
        }
    }
}
#[derive(Serialize, Deserialize)]
struct Item {
    song: Id,
    #[serde(default)]
    key: Option<i32>,
    #[serde(default)]
    by: Option<Id>,
    #[serde(default)]
    at: f64,
}
#[derive(Serialize, Deserialize)]
struct List {
    id: Id,
    name: String,
    owner: Option<Id>,
    #[serde(default)]
    shared: bool,
    #[serde(default)]
    collaborative: bool,
    #[serde(default)]
    created_at: f64,
    #[serde(default)]
    updated_at: f64,
    #[serde(default)]
    items: Vec<Item>,
}
#[derive(Serialize, Deserialize)]
struct Sung {
    data: Performance,
    #[serde(default)]
    sung_ms: f64,
    #[serde(default)]
    xp: f64,
    #[serde(default)]
    facts: Facts,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    trace: Option<String>,
    /// 沒有軌跡時才有，音域要靠它計算。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pitches: Option<String>,
    /// 錄音的檔名。只出現在留在本機的備份，錄音本身不在裡面。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    recording: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum Record {
    Settings { value: Value },
    Song(SongRef),
    Account(Box<Account>),
    Image { account: Id, kind: Kind, data: String },
    Playlist(List),
    Performance(Box<Sung>),
    End { records: u64 },
}
impl Record {
    /// 檔案裡的順序。後面的會用到前面的內容。
    fn rank(&self) -> u8 {
        match self {
            Self::Settings { .. } => 0,
            Self::Song(_) => 1,
            Self::Account(_) => 2,
            Self::Image { .. } => 3,
            Self::Playlist(_) => 4,
            Self::Performance(_) => 5,
            Self::End { .. } => 6,
        }
    }
}

// ---- 寫出 ----
struct Out {
    gz: GzEncoder<BufWriter<File>>,
    sha: Sha256,
    records: u64,
}
impl Out {
    fn line(&mut self, v: &impl Serialize) -> ApiResult<()> {
        let mut b = serde_json::to_vec(v)?;
        b.push(b'\n');
        self.sha.update(&b);
        Ok(self.gz.write_all(&b)?)
    }
    fn add(&mut self, r: Record) -> ApiResult<()> {
        self.records += 1;
        self.line(&r)
    }
}
/// `private`：留在這台電腦上，含 PIN 雜湊與錄音檔名。`traces`：是否含音高軌跡。
#[derive(Clone, Copy)]
pub struct What {
    pub private: bool,
    pub traces: bool,
}
pub struct Written {
    /** 內容的雜湊，不含時間；用來判斷有沒有變動 */
    pub hash: String,
    pub recordings: Vec<String>,
}

/// 寫出目前的狀態。呼叫者的連線要在交易裡，內容才會是同一個時間點。
pub fn write(
    c: &Connection,
    data: &Path,
    set: &AppSettings,
    to: &Path,
    what: What,
) -> ApiResult<Written> {
    if let Some(p) = to.parent() {
        std::fs::create_dir_all(p)?;
    }
    let mut o = Out {
        gz: GzEncoder::new(BufWriter::new(File::create(to)?), Compression::default()),
        sha: Sha256::new(),
        records: 0,
    };
    #[derive(Serialize)]
    struct Top<'a> {
        product: &'a str,
        format: u64,
        #[serde(flatten)]
        rest: Header,
    }
    let mut top = serde_json::to_vec(&Top {
        product: PRODUCT,
        format: FORMAT,
        rest: Header {
            app: env!("CARGO_PKG_VERSION").into(),
            created_at: now_ms(),
            private: what.private,
        },
    })?;
    top.push(b'\n');
    o.gz.write_all(&top)?;
    o.add(Record::Settings { value: public_settings(set)? })?;

    let mut q = c.prepare("WITH used(id) AS (
          SELECT song_id FROM performances p JOIN profiles f ON f.id=p.profile_id WHERE f.role!='guest'
          UNION SELECT song_id FROM favorites v JOIN profiles f ON f.id=v.profile_id WHERE f.role!='guest'
          UNION SELECT song_id FROM playlist_items WHERE song_id IS NOT NULL)
        SELECT u.id, COALESCE(json_extract(s.json,'$.title'),m.title,''), COALESCE(json_extract(s.json,'$.artist'),m.artist,''),
          COALESCE(json_extract(s.json,'$.source.platform'),m.platform), COALESCE(json_extract(s.json,'$.source.external_id'),m.external_id)
        FROM used u LEFT JOIN songs s ON s.id=u.id LEFT JOIN missing_songs m ON m.id=u.id ORDER BY u.id")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        // 本機檔案的編號是內容的雜湊；看起來像路徑的不寫出去。
        let external_id =
            r.get::<_, Option<String>>(4)?.filter(|x| x.len() <= 256 && !x.contains(['/', '\\']));
        o.add(Record::Song(SongRef {
            id: r.get(0)?,
            title: r.get(1)?,
            artist: r.get(2)?,
            platform: r.get(3)?,
            external_id,
        }))?;
    }

    let pairs = |sql: &str, id: &str| -> ApiResult<Vec<(Id, f64)>> {
        Ok(c.prepare_cached(sql)?
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?)
    };
    let mut q = c.prepare("SELECT id,name,role,pin_hash,pin_long,pending,avatar,banner,bio,title,card,singer,ui,xp,queue_limit,created_at FROM profiles WHERE role!='guest' ORDER BY id")?;
    let mut rows = q.query([])?;
    let mut pictures = vec![];
    while let Some(r) = rows.next()? {
        let id: Id = r.get(0)?;
        let hash: Option<String> = r.get(3)?;
        let json = |i: usize| -> ApiResult<Value> {
            Ok(r.get::<_, Option<String>>(i)?
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or(Value::Null))
        };
        let avatar: Option<String> = r.get(6)?;
        let preset = avatar.clone().filter(|a| images::preset_ok(a));
        if avatar.is_some() && preset.is_none() {
            pictures.push((id.clone(), Kind::Avatar));
        }
        if r.get::<_, Option<String>>(7)?.is_some() {
            pictures.push((id.clone(), Kind::Banner));
        }
        let long = r.get(4)?;
        o.add(Record::Account(Box::new(Account {
            role: enum_parse(&r.get::<_, String>(2)?).unwrap_or(Role::Member), pending: r.get(5)?, had_pin: hash.is_some(), pin: hash.filter(|_| what.private).map(|hash| SavedPin { hash, long }),
            name: r.get(1)?, avatar: preset, bio: r.get(8)?, title: r.get(9)?, card: json(10)?, singer: json(11)?, ui: json(12)?, xp: r.get(13)?, queue_limit: r.get(14)?, created_at: r.get(15)?,
            favorites: pairs("SELECT song_id,created_at FROM favorites WHERE profile_id=?1 ORDER BY created_at DESC,song_id LIMIT 50000", &id)?, badges: pairs("SELECT badge_id,earned_at FROM badges WHERE profile_id=?1 ORDER BY badge_id", &id)?, id,
        })))?;
    }
    for (account, kind) in pictures {
        match std::fs::read(picture(data, &account, kind)) {
            Ok(b) => o.add(Record::Image { account, kind, data: B64.encode(b) })?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }

    // 訪客不在備份裡，他們的歌單也不算；沒有主人的共享歌單要留。還在匯入的項目沒有歌，略過。
    let mut q = c.prepare("SELECT p.id,p.name,p.owner,p.shared,p.collaborative,p.created_at,p.updated_at FROM playlists p LEFT JOIN profiles f ON f.id=p.owner WHERE f.id IS NULL OR f.role!='guest' ORDER BY p.id")?;
    let mut rows = q.query([])?;
    let mut inside = c.prepare("SELECT song_id,key,added_by,added_at FROM playlist_items WHERE playlist_id=?1 AND song_id IS NOT NULL ORDER BY pos,id")?;
    while let Some(r) = rows.next()? {
        let id: Id = r.get(0)?;
        let items = inside
            .query_map([&id], |r| {
                Ok(Item { song: r.get(0)?, key: r.get(1)?, by: r.get(2)?, at: r.get(3)? })
            })?
            .collect::<Result<_, _>>()?;
        o.add(Record::Playlist(List {
            id,
            name: r.get(1)?,
            owner: r.get(2)?,
            shared: r.get(3)?,
            collaborative: r.get(4)?,
            created_at: r.get(5)?,
            updated_at: r.get(6)?,
            items,
        }))?;
    }

    let mut q = c.prepare("SELECT p.id,p.song_id,p.profile_id,p.json,p.sung_ms,p.xp,p.facts,p.trace,p.pitch_hist,p.recording,p.voice FROM performances p JOIN profiles f ON f.id=p.profile_id WHERE f.role!='guest' ORDER BY p.sung_at DESC,p.id")?;
    let mut rows = q.query([])?;
    let (mut left, mut recordings) = (if what.traces { TRACES } else { 0 }, vec![]);
    while let Some(r) = rows.next()? {
        let id: Id = r.get(0)?;
        let Ok(mut data) = serde_json::from_str::<Performance>(&r.get::<_, String>(3)?) else {
            tracing::warn!("backup: performance {id} is unreadable");
            continue;
        };
        (data.song_id, data.profile_id, data.room_id, data.recording, data.voice) =
            (r.get(1)?, r.get(2)?, None, None, None);
        data.id = id;
        let trace = r.get::<_, Option<Vec<u8>>>(7)?.filter(|t| t.len() <= left);
        left -= trace.as_ref().map_or(0, Vec::len);
        let pitches = if trace.is_none() {
            r.get::<_, Option<Vec<u8>>>(8)?.map(|b| B64.encode(b))
        } else {
            None
        };
        let recording = r.get::<_, Option<String>>(9)?.filter(|_| what.private);
        if recording.is_some() {
            data.voice =
                r.get::<_, Option<String>>(10)?.and_then(|v| serde_json::from_str(&v).ok());
        }
        recordings.extend(recording.clone());
        o.add(Record::Performance(Box::new(Sung {
            data,
            sung_ms: r.get(4)?,
            xp: r.get(5)?,
            facts: serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default(),
            trace: trace.map(|t| B64.encode(t)),
            pitches,
            recording,
        })))?;
    }
    let end = Record::End { records: o.records };
    o.line(&end)?;
    let f = o.gz.finish()?.into_inner().map_err(|e| AppError::from(e.into_error()))?;
    f.sync_all()?;
    Ok(Written { hash: hex(&o.sha.finalize()), recordings })
}
fn picture(data: &Path, id: &str, kind: Kind) -> PathBuf {
    data.join("avatars").join(format!("{id}-{}.jpg", kind.name()))
}

// ---- 設定 ----
/// 換一台電腦也適用的設定。
const PORTABLE: [&str; 14] = [
    "/locale",
    "/features",
    "/party",
    "/backgrounds",
    "/skin",
    "/difficulty",
    "/ui",
    "/models/languages",
    "/models/split_backing",
    "/models/read_titles",
    "/import/max_video_height",
    "/import/keep_original_audio",
    "/import/lyric_providers",
    "/import/confirm",
];
/// 屬於這台電腦與它的接線、磁碟、網路，預設不還原。
const MACHINE: [&str; 13] = [
    "/scenario",
    "/scenes",
    "/start",
    "/audio",
    "/library_path",
    "/models/tier",
    "/models/overrides",
    "/models/start_vram_mb",
    "/models/wait_for_vram",
    "/models/parallel_jobs",
    "/models/mirror",
    "/import/proxy",
    "/import/storage_limit_gb",
];
const NETWORK: [&str; 1] = ["/network"];

/// 可以寫進檔案的設定：沒有密碼、憑證與指向憑證的路徑。
fn public_settings(s: &AppSettings) -> ApiResult<Value> {
    let mut s = s.clone();
    let secret = |u: &Option<String>| {
        u.as_deref().and_then(|u| url::Url::parse(u).ok()).is_some_and(|u| {
            !u.username().is_empty() || u.password().is_some() || u.query().is_some()
        })
    };
    if secret(&s.models.mirror) {
        s.models.mirror = None;
    }
    if secret(&s.import.proxy) {
        s.import.proxy = None;
    }
    let mut v = serde_json::to_value(&s)?;
    for (at, keys) in [
        ("", &["setup_done", "library_host"][..]),
        ("/models", &["compute_hosts", "prefer_hosts"]),
        ("/network", &["ice_servers", "cert_path", "key_path"]),
        ("/import", &["cookies_file"]),
    ] {
        if let Some(o) = v.pointer_mut(at).and_then(Value::as_object_mut) {
            for k in keys {
                o.remove(*k);
            }
        }
    }
    Ok(v)
}
#[derive(Clone, Copy, Default)]
pub struct Take {
    pub portable: bool,
    pub machine: bool,
    pub network: bool,
}
/// 別台電腦的資料夾在這裡多半不存在，也不該由檔案決定要建立哪個資料夾。
/// 網路路徑連查都不查：光是查詢就會讓 Windows 連到對方的電腦。
fn local_dir(v: &Value) -> bool {
    let Some(x) = v.as_str() else { return false };
    let b = x.as_bytes();
    let shape = if cfg!(windows) {
        b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
    } else {
        x.starts_with('/') && !x.starts_with("//")
    };
    shape && Path::new(x).is_absolute() && Path::new(x).is_dir()
}
/// 把備份的設定疊在目前的設定上。每一段各自檢查，這個版本不能用的略過；備份裡沒有的（密碼等）維持原狀。
fn overlay(now: &AppSettings, saved: &Value, take: Take) -> ApiResult<AppSettings> {
    let mut out = now.clone();
    let parts = PORTABLE
        .iter()
        .filter(|_| take.portable)
        .chain(MACHINE.iter().filter(|_| take.machine))
        .chain(NETWORK.iter().filter(|_| take.machine && take.network));
    for p in parts {
        let Some(new) = saved.pointer(p) else { continue };
        if *p == "/library_path" && !local_dir(new) {
            continue;
        }
        let mut v = serde_json::to_value(&out)?;
        let Some(slot) = v.pointer_mut(p) else { continue };
        // 這個版本新增的欄位保留目前的值。
        replace(slot, new);
        let Ok(mut s) = serde_json::from_value::<AppSettings>(v) else {
            tracing::warn!("backup: skip setting {p}");
            continue;
        };
        (s.setup_done, s.models.compute_hosts, s.library_host, s.network.ice_servers) = (
            now.setup_done,
            now.models.compute_hosts.clone(),
            now.library_host.clone(),
            now.network.ice_servers.clone(),
        );
        match settings::validate(&mut s) {
            Ok(()) => out = s,
            Err(e) => tracing::warn!("backup: skip setting {p}: {}", e.0.message),
        }
    }
    Ok(out)
}
/// 只換掉有給的欄位。
fn replace(to: &mut Value, from: &Value) {
    match (to, from) {
        (Value::Object(t), Value::Object(f)) => {
            for (k, v) in f {
                replace(t.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
        (t, f) => *t = f.clone(),
    }
}
/// 內容不同的設定名稱，例如 `party.fair_queue`。
fn changes(a: &AppSettings, b: &AppSettings) -> ApiResult<Vec<String>> {
    fn walk(a: &Value, b: &Value, at: &str, out: &mut Vec<String>) {
        if let (Value::Object(x), Value::Object(y)) = (a, b) {
            for k in x.keys().chain(y.keys()).collect::<BTreeSet<_>>() {
                let name = if at.is_empty() { k.clone() } else { format!("{at}.{k}") };
                walk(
                    x.get(k).unwrap_or(&Value::Null),
                    y.get(k).unwrap_or(&Value::Null),
                    &name,
                    out,
                );
            }
        } else if a != b {
            out.push(at.into());
        }
    }
    let mut out = vec![];
    walk(&serde_json::to_value(a)?, &serde_json::to_value(b)?, "", &mut out);
    Ok(out)
}
/// 還原後的設定，以及會變動的項目名稱。
pub fn new_settings(
    now: &AppSettings,
    s: &Scan,
    take: Take,
) -> ApiResult<(AppSettings, Vec<String>)> {
    let new = overlay(now, &s.settings, take)?;
    let names = changes(now, &new)?;
    Ok((new, names))
}

// ---- 讀取 ----
struct Reader {
    r: BufReader<GzDecoder<BufReader<File>>>,
    line: Vec<u8>,
    read: u64,
}
fn broken(e: io::Error) -> AppError {
    if matches!(
        e.kind(),
        io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput | io::ErrorKind::UnexpectedEof
    ) {
        damaged("the file is incomplete or was changed")
    } else {
        e.into()
    }
}
impl Reader {
    fn open(p: &Path) -> ApiResult<Self> {
        Ok(Self {
            r: BufReader::with_capacity(256 << 10, GzDecoder::new(BufReader::new(File::open(p)?))),
            line: vec![],
            read: 0,
        })
    }
    fn next(&mut self, max: usize) -> ApiResult<bool> {
        self.line.clear();
        let n =
            (&mut self.r).take(max as u64 + 1).read_until(b'\n', &mut self.line).map_err(broken)?;
        self.read += n as u64;
        if n > max || self.read > MAX_TEXT {
            return Err(damaged("too large"));
        }
        Ok(n > 0)
    }
    /// 讀到結尾才會核對 gzip 的校驗值。後面不能再接別的東西。
    fn finish(self) -> ApiResult<()> {
        let mut r = self.r;
        if !r.fill_buf().map_err(broken)?.is_empty()
            || !r.into_inner().into_inner().fill_buf()?.is_empty()
        {
            return Err(damaged("data after the end"));
        }
        Ok(())
    }
    fn header(&mut self) -> ApiResult<Header> {
        let not_ours = || AppError::invalid("this is not a KeyUp backup");
        match self.next(64 << 10) {
            Ok(true) => {}
            Ok(false) => return Err(not_ours()),
            Err(e) if e.0.code == ErrorCode::InvalidInput => return Err(not_ours()),
            Err(e) => return Err(e),
        }
        let v: Value = serde_json::from_slice(&self.line).map_err(|_| not_ours())?;
        if v["product"] != PRODUCT {
            return Err(not_ours());
        }
        match v["format"].as_u64() {
            // 較新的檔案其餘內容可能完全不同，不再往下讀。
            Some(f) if f > FORMAT => Err(AppError::new(
                ErrorCode::UnsupportedFormat,
                format!("the backup was made by a newer version (format {f})"),
            )),
            Some(FORMAT) => serde_json::from_value(v).map_err(damaged),
            _ => Err(damaged("unknown format")),
        }
    }
}
fn header(p: &Path) -> ApiResult<Header> {
    Reader::open(p)?.header()
}
fn each(p: &Path, mut f: impl FnMut(Record) -> ApiResult<()>) -> ApiResult<Header> {
    let mut r = Reader::open(p)?;
    let h = r.header()?;
    let (mut n, mut rank) = (0, 0);
    loop {
        if !r.next(MAX_LINE)? {
            return Err(damaged("the end is missing"));
        }
        let x: Record = serde_json::from_slice(&r.line)
            .map_err(|e| damaged(format_args!("record {}: {e}", n + 1)))?;
        if x.rank() < rank {
            return Err(damaged("wrong order"));
        }
        rank = x.rank();
        if let Record::End { records } = x {
            if records != n {
                return Err(damaged("records are missing"));
            }
            break;
        }
        n += 1;
        f(x)?;
    }
    r.finish()?;
    Ok(h)
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Counts {
    pub accounts: u32,
    pub performances: u32,
    pub favorites: u32,
    pub playlists: u32,
    pub badges: u32,
}
struct Known {
    id: Id,
    name: String,
    role: Role,
    created_at: f64,
    performances: u32,
}
/// 整份檢查過的備份。
#[derive(Default)]
pub struct Scan {
    pub header: Header,
    pub counts: Counts,
    accounts: Vec<Known>,
    settings: Value,
    pictures: HashSet<(Id, Kind)>,
}

/// 從頭到尾檢查一次，不碰資料庫。`stage` 有值時把圖片存成 `<帳號>-<種類>.jpg`。
/// 這台電腦自己寫的檔案（`trusted`）圖片照原樣；其他的重新編碼，和上傳頭像一樣。
pub fn scan(p: &Path, trusted: bool, stage: Option<&Path>) -> ApiResult<Scan> {
    if std::fs::metadata(p)?.len() > MAX_FILE {
        return Err(crate::api::uploads::too_large());
    }
    let mut s = Scan::default();
    let (mut at, mut songs, mut lists, mut sung) =
        (HashMap::<Id, usize>::new(), HashSet::<Id>::new(), 0u64, 0u64);
    let ok = |id: &str| if is_id(id) { Ok(()) } else { Err(damaged("bad id")) };
    let time = |t: f64| if (0.0..1e14).contains(&t) { Ok(()) } else { Err(damaged("bad time")) };
    let header = each(p, |r| {
        match r {
            Record::Settings { value } => {
                if !s.settings.is_null() || !value.is_object() {
                    return Err(damaged("settings"));
                }
                s.settings = value;
            }
            Record::Song(x) => {
                ok(&x.id)?;
                if !songs.insert(x.id) || songs.len() > MAX_SONGS {
                    return Err(damaged("songs"));
                }
            }
            Record::Account(a) => {
                ok(&a.id)?;
                time(a.created_at)?;
                let name =
                    profiles::name_ok(&a.name).map_err(|_| damaged("an account has no name"))?;
                if a.role == Role::Guest
                    || a.favorites.len() > MAX_FAVORITES
                    || a.badges.len() > 1000
                {
                    return Err(damaged("account"));
                }
                for (id, t) in a.favorites.iter().chain(&a.badges) {
                    ok(id)?;
                    time(*t)?;
                }
                if at.insert(a.id.clone(), s.accounts.len()).is_some() || at.len() > MAX_ACCOUNTS {
                    return Err(damaged("accounts"));
                }
                s.counts.accounts += 1;
                s.counts.favorites += a.favorites.len() as u32;
                s.counts.badges += a.badges.len() as u32;
                s.accounts.push(Known {
                    id: a.id,
                    name,
                    role: a.role,
                    created_at: a.created_at,
                    performances: 0,
                });
            }
            Record::Image { account, kind, data } => {
                if !at.contains_key(&account) || !s.pictures.insert((account.clone(), kind)) {
                    return Err(damaged("picture"));
                }
                let b = B64.decode(data).map_err(|_| damaged("picture"))?;
                let b = if trusted {
                    b
                } else {
                    let (w, h) = kind.size();
                    images::reencode(&b, w, h).map_err(|_| damaged("a picture cannot be read"))?
                };
                if let Some(d) = stage {
                    std::fs::write(d.join(format!("{account}-{}.jpg", kind.name())), b)?;
                }
            }
            Record::Playlist(l) => {
                ok(&l.id)?;
                playlists::name_ok(&l.name).map_err(|_| damaged("a playlist has no name"))?;
                for t in [l.created_at, l.updated_at] {
                    time(t)?;
                }
                for i in &l.items {
                    ok(&i.song)?;
                    time(i.at)?;
                }
                lists += 1;
                if lists > MAX_LISTS
                    || l.items.len() > playlists::MAX_ITEMS as usize
                    || l.owner.is_some_and(|o| !at.contains_key(&o))
                {
                    return Err(damaged("playlist"));
                }
                s.counts.playlists += 1;
            }
            Record::Performance(x) => {
                ok(&x.data.id)?;
                ok(&x.data.song_id)?;
                time(x.data.sung_at)?;
                sung += 1;
                let who = x
                    .data
                    .profile_id
                    .as_ref()
                    .and_then(|i| at.get(i))
                    .ok_or_else(|| damaged("a score belongs to nobody"))?;
                if sung > MAX_PERFORMANCES || x.data.partners.len() > 16 {
                    return Err(damaged("score"));
                }
                if let Some(mut sc) = x.data.score {
                    performances::sanitize_score(&mut sc).map_err(|_| damaged("score"))?;
                }
                trace_of(&x.trace)?;
                pitches_of(&x.pitches)?;
                s.accounts[*who].performances += 1;
                s.counts.performances += 1;
            }
            Record::End { .. } => {}
        }
        Ok(())
    })?;
    s.header = header;
    Ok(s)
}
fn trace_of(t: &Option<String>) -> ApiResult<Option<Vec<u8>>> {
    let Some(t) = t else { return Ok(None) };
    B64.decode(t)
        .ok()
        .filter(|b| b.len() % 2 == 0 && b.len() <= 800_000)
        .map(Some)
        .ok_or_else(|| damaged("pitch trace"))
}
fn pitches_of(t: &Option<String>) -> ApiResult<Option<Vec<u8>>> {
    let Some(t) = t else { return Ok(None) };
    B64.decode(t).ok().filter(|b| b.len() == 512).map(Some).ok_or_else(|| damaged("pitches"))
}

// ---- 套用 ----
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /** 換成備份的內容 */
    Replace,
    /** 只補上這裡沒有的 */
    Merge,
}
#[derive(Debug, Clone, Serialize)]
pub struct Renamed {
    pub from: String,
    pub to: String,
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct Effect {
    pub accounts_added: Vec<String>,
    pub accounts_removed: Vec<String>,
    pub accounts_updated: Vec<String>,
    pub renamed: Vec<Renamed>,
    /// 原本有 PIN、但檔案裡沒有的人。
    pub needs_pin: Vec<String>,
    /// 原本是擁有者，還原後是成員。
    pub demoted: Vec<String>,
    pub performances_added: u32,
    pub performances_removed: u32,
    pub playlists_added: u32,
    pub playlists_removed: u32,
    pub favorites_added: u32,
    pub favorites_removed: u32,
    /// 這裡還沒有的歌。成績先留著，歌曲加入時接回去。
    pub missing_songs: u32,
}
#[derive(Serialize)]
pub struct AccountInfo {
    pub id: Id,
    pub name: String,
    pub here: bool,
    pub performances: u32,
}

/// 備份裡的哪個帳號就是目前登入的擁有者。沒指定時：同一個帳號；否則是備份裡最早的擁有者，但他不能已經在這裡。
pub fn who_am_i(
    c: &Connection,
    s: &Scan,
    me: &str,
    asked: Option<Option<Id>>,
) -> ApiResult<Option<Id>> {
    let here = |id: &str| -> ApiResult<bool> { Ok(profiles::get(c, id)?.is_some()) };
    let same = s.accounts.iter().any(|a| a.id == me);
    match asked {
        Some(None) if same => Err(AppError::invalid("your own account is in the backup")),
        Some(None) => Ok(None),
        Some(Some(id)) if id == me && same => Ok(Some(id)),
        Some(Some(id)) if !same && s.accounts.iter().any(|a| a.id == id) && !here(&id)? => {
            Ok(Some(id))
        }
        Some(Some(_)) => Err(AppError::invalid("this account cannot become yours")),
        None if same => Ok(Some(me.into())),
        None => match s
            .accounts
            .iter()
            .filter(|a| a.role == Role::Owner)
            .min_by(|a, b| a.created_at.total_cmp(&b.created_at))
        {
            Some(o) if !here(&o.id)? => Ok(Some(o.id.clone())),
            _ => Ok(None),
        },
    }
}
pub fn accounts(c: &Connection, s: &Scan) -> ApiResult<Vec<AccountInfo>> {
    s.accounts
        .iter()
        .map(|a| {
            Ok(AccountInfo {
                id: a.id.clone(),
                name: a.name.clone(),
                here: profiles::get(c, &a.id)?.is_some(),
                performances: a.performances,
            })
        })
        .collect()
}

pub struct Plan<'a> {
    pub file: &'a Path,
    pub scan: &'a Scan,
    pub mode: Mode,
    /** 目前登入的擁有者 */
    pub me: &'a str,
    /** 備份裡的他 */
    pub you: Option<Id>,
    pub trusted: bool,
    pub data: &'a Path,
}
/// 圖片的最後一步：有值是要搬進來的檔名，沒有值是刪除。
pub struct Picture {
    to: PathBuf,
    from: Option<String>,
}
#[derive(Default)]
pub struct Applied {
    pub effect: Effect,
    /** 失效的登入與憑證 */
    pub revoked: Vec<String>,
    pub pictures: Vec<Picture>,
    /** 有變動的歌單 */
    pub lists: Vec<Id>,
}

/// 這裡的帳號：名稱、是不是擁有者、有沒有 PIN、是不是訪客。
struct Local {
    name: String,
    owner: bool,
    pin: bool,
    guest: bool,
}
/// 不重複的名稱，過長時截短。
fn free_name(name: &str, taken: &HashSet<String>) -> String {
    if !taken.contains(&name.to_lowercase()) {
        return name.into();
    }
    (2..)
        .map(|n| {
            let end = format!(" {n}");
            format!("{}{end}", clean_text(name, 24 - end.len()))
        })
        .find(|n| !taken.contains(&n.to_lowercase()))
        .unwrap_or_default()
}
/// 個人資料、最愛與徽章的內容，用來判斷取代之後有沒有不同。上傳的圖片網址含還原時間，有圖片的人一律算有更新。
fn face(c: &Connection, id: &str) -> ApiResult<String> {
    Ok(c.prepare_cached("SELECT json_array(name,role,avatar,banner,bio,title,json(card),json(singer),json(ui),xp,queue_limit,
        (SELECT json_group_array(song_id) FROM (SELECT song_id FROM favorites WHERE profile_id=?1 ORDER BY song_id)),
        (SELECT json_group_array(badge_id) FROM (SELECT badge_id FROM badges WHERE profile_id=?1 ORDER BY badge_id))) FROM profiles WHERE id=?1")?.query_row([id], |r| r.get(0))?)
}
/// 缺的欄位用預設值，整段不能用時也是。
fn over<T: Serialize + serde::de::DeserializeOwned>(base: T, v: &Value) -> T {
    let made = serde_json::to_value(&base).ok().filter(|_| v.is_object()).and_then(|mut b| {
        replace(&mut b, v);
        serde_json::from_value(b).ok()
    });
    made.unwrap_or(base)
}

/// 在交易裡套用。回傳 Err 時呼叫者的交易會全部回復；圖片由呼叫者最後才搬。
pub fn apply(c: &Connection, p: &Plan) -> ApiResult<Applied> {
    let (mut out, mut fx) = (Applied::default(), Effect::default());
    let replace_all = p.mode == Mode::Replace;
    let mut local: HashMap<Id, Local> = c
        .prepare("SELECT id,name,role,pin_hash IS NOT NULL FROM profiles")?
        .query_map([], |r| {
            let role: String = r.get(2)?;
            Ok((
                r.get(0)?,
                Local {
                    name: r.get(1)?,
                    owner: role == "owner",
                    guest: role == "guest",
                    pin: r.get(3)?,
                },
            ))
        })?
        .collect::<Result<_, _>>()?;
    // 檔案裡的帳號 → 這裡的帳號
    let ids: HashMap<Id, Id> = p
        .scan
        .accounts
        .iter()
        .map(|a| {
            (
                a.id.clone(),
                if p.you.as_ref() == Some(&a.id) { p.me.to_string() } else { a.id.clone() },
            )
        })
        .collect();
    let targets: HashSet<&Id> = ids.values().collect();
    let old_lists: HashSet<Id> = if replace_all {
        c.prepare("SELECT id FROM playlists")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?
    } else {
        HashSet::new()
    };
    let (mut old_songs, mut had_favorites) =
        (HashSet::<Id>::new(), HashMap::<Id, HashSet<Id>>::new());
    if replace_all {
        // 訪客與其他擁有者留著：擁有者不能因為還原而登不進來。
        let removed: Vec<Id> = local
            .iter()
            .filter(|(id, l)| !l.owner && !l.guest && !targets.contains(id))
            .map(|x| x.0.clone())
            .collect();
        for id in targets.iter().copied().chain(&removed) {
            old_songs.extend(
                c.prepare_cached("SELECT id FROM performances WHERE profile_id=?1")?
                    .query_map([id], |r| r.get::<_, Id>(0))?
                    .collect::<Result<Vec<_>, _>>()?,
            );
            c.execute("DELETE FROM playlists WHERE owner=?1", [id])?;
        }
        c.execute("DELETE FROM playlists WHERE owner IS NULL", [])?;
        for id in &removed {
            out.revoked.extend(profiles::credentials(c, id)?);
            c.execute("DELETE FROM performances WHERE profile_id=?1", [id])?;
            fx.favorites_removed +=
                c.execute("DELETE FROM favorites WHERE profile_id=?1", [id])? as u32;
            c.execute("DELETE FROM profiles WHERE id=?1", [id])?;
            for k in [Kind::Avatar, Kind::Banner] {
                out.pictures.push(Picture { to: picture(p.data, id, k), from: None });
            }
            if let Some(l) = local.remove(id) {
                fx.accounts_removed.push(l.name);
            }
        }
    }
    // 名稱：合併時這裡的都保留；取代時只保留不在檔案裡的。
    let mut taken: HashSet<String> = local
        .iter()
        .filter(|(id, l)| !(l.guest || replace_all && targets.contains(id)))
        .map(|x| x.1.name.to_lowercase())
        .collect();
    let mut songs: HashMap<Id, Id> = HashMap::new();
    let song = |songs: &HashMap<Id, Id>, id: &Id| songs.get(id).unwrap_or(id).clone();
    // 合併時既有帳號拿到的經驗值，以及有變動的人。
    let (mut gained, mut touched) = (HashMap::<Id, f64>::new(), HashSet::<Id>::new());
    let mut faces = HashMap::<Id, String>::new();
    let (mut seen, mut lists) = (HashSet::<Id>::new(), HashSet::<Id>::new());
    let mut open: HashSet<(Id, Kind)> = HashSet::new();
    let stamp = now_ms() as u64;
    each(p.file, |r| {
        match r {
            Record::Settings { .. } | Record::End { .. } => {}
            Record::Song(s) => {
                if library::get(c, &s.id)?.is_some_and(|x| !x.temporary) {
                    return Ok(());
                }
                let platform = s.platform.as_deref().and_then(enum_parse::<Platform>);
                let external = s.external_id.filter(|x| !x.is_empty() && x.len() <= 256);
                // 同一支影片已經用別的編號匯入。
                if let (Some(f), Some(e)) = (platform, &external)
                    && let Some(id) = library::by_source(c, f, e)?
                {
                    songs.insert(s.id, id);
                    return Ok(());
                }
                c.execute("INSERT INTO missing_songs(id,title,artist,platform,external_id) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(id) DO UPDATE SET title=excluded.title,artist=excluded.artist,platform=excluded.platform,external_id=excluded.external_id",
                    params![s.id, clean_text(&s.title, 300), clean_text(&s.artist, 300), platform.map(|f| enum_str(&f)), external])?;
                fx.missing_songs += 1;
            }
            Record::Account(a) => {
                let a = *a;
                let id = ids.get(&a.id).cloned().ok_or_else(|| damaged("account"))?;
                let have = local.get(&id).filter(|l| !l.guest);
                let guest = local.get(&id).is_some_and(|l| l.guest);
                let wanted = profiles::name_ok(&a.name)?;
                let earned: Vec<&(Id, f64)> =
                    a.badges.iter().filter(|b| badges::known(&b.0)).collect();
                let has = |b: &Id| earned.iter().any(|x| x.0 == *b);
                if have.is_none() || replace_all {
                    let name = free_name(&wanted, &taken);
                    taken.insert(name.to_lowercase());
                    if name != wanted {
                        fx.renamed.push(Renamed { from: wanted, to: name.clone() });
                    }
                    if !local.contains_key(&id) {
                        let pin = a
                            .pin
                            .clone()
                            .filter(|h| p.trusted && argon2::PasswordHash::new(&h.hash).is_ok());
                        // 沒有 PIN 的擁有者，任何坐在主機前的人都能登入，所以先當成員。
                        let owner = a.role == Role::Owner && pin.as_ref().is_some_and(|h| h.long);
                        if a.role == Role::Owner && !owner {
                            fx.demoted.push(name.clone());
                        }
                        if a.had_pin && pin.is_none() {
                            fx.needs_pin.push(name.clone());
                        }
                        c.execute("INSERT INTO profiles(id,name,role,pin_hash,pin_long,pending,card,singer,created_at) VALUES(?1,?2,?3,?4,?5,?6,'{}','{}',?7)",
                            params![id, name, if owner { "owner" } else { "member" }, pin.as_ref().map(|h| &h.hash), pin.as_ref().is_some_and(|h| h.long), a.pending, a.created_at])?;
                        fx.accounts_added.push(name.clone());
                    } else {
                        faces.insert(id.clone(), face(c, &id)?);
                        if guest {
                            c.execute(
                                "UPDATE profiles SET role='member',pending=?2 WHERE id=?1",
                                params![id, a.pending],
                            )?;
                        }
                        // 這裡的 PIN 與角色不變。
                        if a.had_pin && id != p.me && !have.is_some_and(|l| l.pin) {
                            fx.needs_pin.push(name.clone());
                        }
                    }
                    let mut card: ProfileCard = over(profiles::default_card(&id), &a.card);
                    if !is_color(&card.color) || card.pattern.len() > 40 {
                        card = profiles::default_card(&id);
                    }
                    card.badges.retain(has);
                    card.badges.truncate(3);
                    card.favorite_song =
                        card.favorite_song.filter(|s| is_id(s)).map(|s| song(&songs, &s));
                    let mut singer: SingerPrefs = over(SingerPrefs::default(), &a.singer);
                    singer.guide_level = singer.guide_level.clamp(0.0, 1.5);
                    singer.fx = singer.fx.map(VoiceFx::clamped);
                    let ui =
                        a.ui.is_object()
                            .then(|| over(UiPrefs::default(), &a.ui))
                            .filter(|u| settings::validate_ui(u).is_ok())
                            .map(|u| serde_json::to_string(&u))
                            .transpose()?;
                    let xp = a.xp.clamp(0.0, 1e9);
                    c.execute("UPDATE profiles SET name=?2,avatar=?3,banner=NULL,bio=?4,title=?5,card=?6,singer=?7,ui=?8,xp=?9,level=?10,queue_limit=?11 WHERE id=?1", params![id, name, a.avatar.filter(|x| images::preset_ok(x)),
                        clean_text(&a.bio, 300), a.title.filter(has), serde_json::to_string(&card)?, serde_json::to_string(&singer)?, ui, xp, level_of(xp).0, a.queue_limit.filter(|n| *n <= 99)])?;
                    c.execute("DELETE FROM badges WHERE profile_id=?1", [&id])?;
                    let old: HashSet<Id> = c
                        .prepare_cached(
                            "DELETE FROM favorites WHERE profile_id=?1 RETURNING song_id",
                        )?
                        .query_map([&id], |r| r.get(0))?
                        .collect::<Result<_, _>>()?;
                    fx.favorites_removed += old.len() as u32;
                    had_favorites.insert(id.clone(), old);
                    for k in [Kind::Avatar, Kind::Banner] {
                        open.insert((id.clone(), k));
                        if !p.scan.pictures.contains(&(a.id.clone(), k)) {
                            out.pictures.push(Picture { to: picture(p.data, &id, k), from: None });
                        }
                    }
                } else {
                    // 合併：只填空白的地方。
                    let (avatar, banner): (bool, bool) = c.query_row(
                        "SELECT avatar IS NULL,banner IS NULL FROM profiles WHERE id=?1",
                        [&id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )?;
                    if avatar {
                        open.insert((id.clone(), Kind::Avatar));
                        c.execute(
                            "UPDATE profiles SET avatar=?2 WHERE id=?1",
                            params![id, a.avatar.filter(|x| images::preset_ok(x))],
                        )?;
                    }
                    if banner {
                        open.insert((id.clone(), Kind::Banner));
                    }
                    if c.execute(
                        "UPDATE profiles SET bio=?2 WHERE id=?1 AND bio='' AND ?2!=''",
                        params![id, clean_text(&a.bio, 300)],
                    )? > 0
                    {
                        touched.insert(id.clone());
                    }
                    gained.insert(id.clone(), 0.0);
                }
                for (b, t) in earned {
                    if c.execute("INSERT OR IGNORE INTO badges(profile_id,badge_id,earned_at) VALUES(?1,?2,?3)", params![id, b, t])? > 0 { touched.insert(id.clone()); }
                }
                for (s, t) in &a.favorites {
                    let s = song(&songs, s);
                    if c.execute("INSERT OR IGNORE INTO favorites(profile_id,song_id,created_at) VALUES(?1,?2,?3)", params![id, s, t])? == 0 { continue; }
                    // 原本就有的不算增減。
                    if had_favorites.get(&id).is_some_and(|h| h.contains(&s)) {
                        fx.favorites_removed -= 1;
                    } else {
                        fx.favorites_added += 1;
                        touched.insert(id.clone());
                    }
                }
            }
            Record::Image { account, kind, .. } => {
                let id = &ids[&account];
                if !open.contains(&(id.clone(), kind)) {
                    return Ok(());
                }
                c.execute(
                    &format!("UPDATE profiles SET {}=?2 WHERE id=?1", kind.name()),
                    params![id, format!("/api/v1/profiles/{id}/{}?v={stamp}", kind.name())],
                )?;
                out.pictures.push(Picture {
                    to: picture(p.data, id, kind),
                    from: Some(format!("{account}-{}.jpg", kind.name())),
                });
                touched.insert(id.clone());
            }
            Record::Playlist(l) => {
                let owner = l.owner.map(|o| ids[&o].clone());
                // 沒有主人的歌單只有共享時才看得到。
                let shared = l.shared || l.collaborative || owner.is_none();
                let new = c.execute("INSERT OR IGNORE INTO playlists(id,name,owner,shared,collaborative,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7)", params![l.id, playlists::name_ok(&l.name)?, owner, shared, l.collaborative, l.created_at, l.updated_at])?;
                lists.insert(l.id.clone());
                if new == 0 {
                    return Ok(());
                }
                if !old_lists.contains(&l.id) {
                    fx.playlists_added += 1;
                }
                let mut st = c.prepare_cached("INSERT INTO playlist_items(id,playlist_id,pos,song_id,key,added_by,added_at) VALUES(?1,?2,?3,?4,?5,?6,?7)")?;
                for (n, i) in l.items.iter().enumerate() {
                    st.execute(params![
                        new_id(),
                        l.id,
                        n as i64 + 1,
                        song(&songs, &i.song),
                        i.key.map(|k| k.clamp(-12, 12)),
                        i.by.as_ref().and_then(|b| ids.get(b)),
                        i.at
                    ])?;
                }
                out.lists.push(l.id);
            }
            Record::Performance(x) => {
                let x = *x;
                let mut d = x.data;
                let who = d
                    .profile_id
                    .as_ref()
                    .and_then(|i| ids.get(i))
                    .cloned()
                    .ok_or_else(|| damaged("score"))?;
                if !seen.insert(d.id.clone()) {
                    return Ok(());
                }
                let xp = x.xp.clamp(0.0, 400.0);
                match c
                    .prepare_cached("SELECT profile_id FROM performances WHERE id=?1")?
                    .query_row([&d.id], |r| r.get::<_, Option<Id>>(0))
                    .optional()?
                {
                    Some(Some(_)) => return Ok(()),
                    // 帳號刪除後不再掛名的成績，接回原來的人。
                    Some(None) => {
                        c.execute(
                            "UPDATE performances SET profile_id=?2 WHERE id=?1",
                            params![d.id, who],
                        )?;
                    }
                    None => {
                        d.song_id = song(&songs, &d.song_id);
                        (d.song_title, d.song_artist) =
                            (clean_text(&d.song_title, 300), clean_text(&d.song_artist, 300));
                        (d.key, d.rate) = (d.key.clamp(-12, 12), d.rate.clamp(0.25, 2.0));
                        (d.profile_id, d.room_id, d.recording) = (Some(who.clone()), None, None);
                        d.partners = d
                            .partners
                            .into_iter()
                            .map(|i| ids.get(&i).cloned().unwrap_or(i))
                            .filter(|i| is_id(i))
                            .collect();
                        if let Some(s) = &mut d.score {
                            performances::sanitize_score(s)?;
                            s.trace = vec![];
                        }
                        // 統計用的摘要以檢查過的成績為準。
                        let facts = Facts {
                            breakdown: d.score.as_ref().map(|s| s.breakdown.clone()),
                            artist: d.song_artist.clone(),
                            ..x.facts
                        };
                        let trace = trace_of(&x.trace)?;
                        let pitches = match &trace {
                            Some(t) => Some(performances::pitch_counts(t)),
                            None => pitches_of(&x.pitches)?,
                        };
                        // 錄音留在原處，檔案還在才接回去。
                        d.take = d.take.filter(|t| is_id(t));
                        d.relay = d.relay.filter(|r| r.len() <= 5000);
                        let voice =
                            d.voice.take().map(|v| serde_json::to_string(&v)).transpose()?;
                        let recording = x.recording.filter(|f| {
                            p.trusted
                                && !f.contains(['/', '\\', ':'])
                                && p.data.join("recordings").join(f).is_file()
                        });
                        c.prepare_cached("INSERT INTO performances(id,song_id,profile_id,json,total,coverage,sung_ms,xp,sung_at,facts,trace,pitch_hist,recording,take,voice) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)")?
                            .execute(params![d.id, d.song_id, who, serde_json::to_string(&d)?, d.score.as_ref().map(|s| s.total as f64), d.score.as_ref().map_or(1.0, |s| s.coverage as f64), x.sung_ms.clamp(0.0, 86_400_000.0), xp, d.sung_at, serde_json::to_string(&facts)?, trace, pitches, recording, d.take, voice.filter(|_| recording.is_some())])?;
                    }
                }
                if !old_songs.contains(&d.id) {
                    fx.performances_added += 1;
                }
                if let Some(g) = gained.get_mut(&who) {
                    *g += xp;
                    touched.insert(who);
                }
            }
        }
        Ok(())
    })?;
    if replace_all {
        let mut del = c.prepare("DELETE FROM performances WHERE id=?1")?;
        for id in old_songs.iter().filter(|i| !seen.contains(*i)) {
            del.execute([id])?;
            fx.performances_removed += 1;
        }
        for id in old_lists.iter().filter(|i| !lists.contains(*i)) {
            if c.query_row("SELECT NOT EXISTS(SELECT 1 FROM playlists WHERE id=?1)", [id], |r| {
                r.get(0)
            })? {
                fx.playlists_removed += 1;
                out.lists.push(id.clone());
            }
        }
    }
    for (id, old) in &faces {
        if face(c, id)? != *old {
            fx.accounts_updated.push(profiles::need(c, id)?.name);
        }
    }
    for (id, xp) in &gained {
        if *xp > 0.0 {
            let total: f64 = c.query_row(
                "UPDATE profiles SET xp=xp+?2 WHERE id=?1 RETURNING xp",
                params![id, xp],
                |r| r.get(0),
            )?;
            c.execute("UPDATE profiles SET level=?2 WHERE id=?1", params![id, level_of(total).0])?;
            badges::award(c, id)?;
        }
        if touched.contains(id)
            && let Some(l) = local.get(id)
        {
            fx.accounts_updated.push(l.name.clone());
        }
    }
    c.execute("DELETE FROM missing_songs WHERE id NOT IN (SELECT song_id FROM performances UNION SELECT song_id FROM favorites UNION SELECT song_id FROM playlist_items WHERE song_id IS NOT NULL)", [])?;
    // 防呆：不論檔案寫了什麼，目前的擁有者一定還在。
    if profiles::need(c, p.me)?.role != Role::Owner {
        return Err(AppError::internal("the owner would be locked out"));
    }
    for v in [
        &mut fx.accounts_added,
        &mut fx.accounts_removed,
        &mut fx.accounts_updated,
        &mut fx.needs_pin,
        &mut fx.demoted,
    ] {
        v.sort();
    }
    out.effect = fx;
    Ok(out)
}

/// 搬動圖片。這個值消失前沒有呼叫 `keep`，就全部搬回去。
pub struct Swap {
    done: Vec<(PathBuf, Option<PathBuf>)>,
    kept: bool,
}
impl Swap {
    /// `stage` 是 `scan` 存放圖片的資料夾，被換掉的也先放在這裡。
    pub fn run(list: &[Picture], stage: &Path) -> ApiResult<Self> {
        let mut s = Self { done: vec![], kept: false };
        for (n, x) in list.iter().enumerate() {
            if let Some(d) = x.to.parent() {
                std::fs::create_dir_all(d)?;
            }
            let old = stage.join(format!("old-{n}"));
            let old = match std::fs::rename(&x.to, &old) {
                Ok(()) => Some(old),
                Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                Err(e) => return Err(e.into()),
            };
            s.done.push((x.to.clone(), old));
            if let Some(f) = &x.from {
                std::fs::rename(stage.join(f), &x.to)?;
            }
        }
        Ok(s)
    }
    pub fn keep(mut self) {
        self.kept = true;
    }
}
impl Drop for Swap {
    fn drop(&mut self) {
        if self.kept {
            return;
        }
        for (to, old) in self.done.iter().rev() {
            let r = match old {
                Some(o) => std::fs::rename(o, to),
                None => match std::fs::remove_file(to) {
                    Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                    _ => Ok(()),
                },
            };
            if let Err(e) = r {
                tracing::error!("put back {}: {e}", to.display());
            }
        }
    }
}

/// 歌曲加入曲庫時呼叫：還原時缺的歌若是同一首（同一個來源），把成績、最愛與歌單接過來。
pub fn song_arrived(c: &Connection, s: &Song) -> ApiResult<()> {
    if s.temporary || !s.readiness.playable {
        return Ok(());
    }
    let ids: Vec<Id> = c
        .prepare_cached(
            "SELECT id FROM missing_songs WHERE id=?1 OR (platform=?2 AND external_id=?3)",
        )?
        .query_map(params![s.id, enum_str(&s.source.platform), s.source.external_id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for old in ids {
        if old != s.id {
            for t in ["performances", "playlist_items"] {
                c.execute(&format!("UPDATE {t} SET song_id=?2 WHERE song_id=?1"), [&old, &s.id])?;
            }
            // 兩邊都有時留一筆。
            c.execute("UPDATE OR IGNORE favorites SET song_id=?2 WHERE song_id=?1", [&old, &s.id])?;
            c.execute("DELETE FROM favorites WHERE song_id=?1", [&old])?;
        }
        c.execute("DELETE FROM missing_songs WHERE id=?1", [&old])?;
    }
    Ok(())
}

// ---- 留在這台電腦上的備份 ----
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CopyKind {
    Daily,
    BeforeRestore,
}
#[derive(Debug, Clone, Serialize)]
pub struct Copy {
    pub id: Id,
    pub kind: CopyKind,
    pub created_at: f64,
    pub bytes: f64,
}
const DAILY: &str = "daily-";
const BEFORE: &str = "before-";
/// 暫存檔的開頭，過期會清掉。
const TEMP: &str = "tmp-";
const KEEP_DAILY: usize = 7;
const KEEP_BEFORE: usize = 3;
const DAY_MS: f64 = 86_400_000.0;
/// 還原前的備份保留多久。它提到的錄音也留到這時候。
const BEFORE_MS: f64 = 30.0 * DAY_MS;
/// 磁碟至少要留這麼多才寫備份。
pub const SPARE: u64 = 1 << 30;

fn dir(data: &Path) -> PathBuf {
    data.join("backups")
}
pub fn temp(data: &Path) -> PathBuf {
    dir(data).join(format!("{TEMP}{}", hex(&random_bytes::<8>())))
}
fn copy_name(kind: CopyKind) -> String {
    format!(
        "{}{}-{}",
        if kind == CopyKind::Daily { DAILY } else { BEFORE },
        chrono::Local::now().format("%Y%m%d-%H%M%S"),
        hex(&random_bytes::<3>())
    )
}
/// 新的在前。
pub fn copies(data: &Path) -> Vec<Copy> {
    let mut v: Vec<Copy> = std::fs::read_dir(dir(data))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let id =
                e.file_name().to_string_lossy().strip_suffix(&format!(".{EXTENSION}"))?.to_string();
            let kind = if id.starts_with(DAILY) {
                CopyKind::Daily
            } else if id.starts_with(BEFORE) {
                CopyKind::BeforeRestore
            } else {
                return None;
            };
            Some(Copy {
                kind,
                created_at: header(&e.path()).ok()?.created_at,
                bytes: e.metadata().ok()?.len() as f64,
                id,
            })
        })
        .collect();
    v.sort_by(|a, b| b.created_at.total_cmp(&a.created_at).then_with(|| b.id.cmp(&a.id)));
    v
}
pub fn copy_path(data: &Path, id: &str) -> Option<PathBuf> {
    let p = dir(data).join(format!("{id}.{EXTENSION}"));
    (is_id(id) && (id.starts_with(DAILY) || id.starts_with(BEFORE)) && p.is_file()).then_some(p)
}
fn sidecar(data: &Path, id: &str) -> PathBuf {
    dir(data).join(format!("{id}.recordings.json"))
}
/// 還原前的狀態。在同一個交易裡先寫這一份，中間不會漏掉別人的成績。
pub fn before(c: &Connection, data: &Path, set: &AppSettings) -> ApiResult<Id> {
    let (id, tmp) = (copy_name(CopyKind::BeforeRestore), temp(data));
    let r = write(c, data, set, &tmp, What { private: true, traces: true }).and_then(|w| {
        // 先記下要保留的錄音，備份才算完成。
        library::write_json(&sidecar(data, &id), &w.recordings)?;
        Ok(std::fs::rename(&tmp, dir(data).join(format!("{id}.{EXTENSION}")))?)
    });
    if let Err(e) = r {
        let _ = std::fs::remove_file(&tmp);
        let _ = std::fs::remove_file(sidecar(data, &id));
        return Err(e);
    }
    Ok(id)
}
pub fn forget(data: &Path, id: &str) {
    if let Some(p) = copy_path(data, id) {
        let _ = std::fs::remove_file(p);
        let _ = std::fs::remove_file(sidecar(data, id));
    }
}
/// 刪掉太舊的備份與過期的暫存檔。
pub fn prune(data: &Path, now: f64) {
    let all = copies(data);
    for (kind, keep) in [(CopyKind::Daily, KEEP_DAILY), (CopyKind::BeforeRestore, KEEP_BEFORE)] {
        for (n, x) in all.iter().filter(|x| x.kind == kind).enumerate() {
            if n >= keep || (kind == CopyKind::BeforeRestore && now - x.created_at > BEFORE_MS) {
                forget(data, &x.id);
            }
        }
    }
    for e in std::fs::read_dir(dir(data))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(TEMP))
    {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|d| d.as_secs() > 2 * 3600);
        if old {
            let _ = if e.path().is_dir() {
                std::fs::remove_dir_all(e.path())
            } else {
                std::fs::remove_file(e.path())
            };
        }
    }
}
/// 還能復原的備份提到的錄音，不能當成沒人要的檔案刪掉。讀不到時回傳錯誤，這次就都不刪。
pub fn recordings(data: &Path) -> ApiResult<HashSet<String>> {
    let mut out = HashSet::new();
    for x in copies(data).iter().filter(|x| x.kind == CopyKind::BeforeRestore) {
        out.extend(library::read_json::<Vec<String>>(&sidecar(data, &x.id))?.unwrap_or_default());
    }
    Ok(out)
}
#[derive(Serialize, Deserialize)]
struct LastDaily {
    at: f64,
    hash: String,
}
const LAST: &str = "backup_daily";
/// 一天一次，和上一份內容相同時不留新的。不含音高軌跡，所以很小。回傳有沒有留下新的一份。
pub fn daily(app: &crate::state::App, now: f64) -> ApiResult<bool> {
    let data = &app.cfg.data_dir;
    prune(data, now);
    let set = app.settings();
    if !set.setup_done || (app.cfg.disk_free)(data).is_some_and(|f| f < SPARE) {
        return Ok(false);
    }
    let last: Option<LastDaily> = app
        .db
        .read_sync(|c| crate::db::meta_get(c, LAST))?
        .and_then(|j| serde_json::from_str(&j).ok());
    if last.as_ref().is_some_and(|l| (0.0..DAY_MS).contains(&(now - l.at))) {
        return Ok(false);
    }
    let tmp = temp(data);
    let made = app.db.read_sync(|c| {
        let t = c.unchecked_transaction()?;
        write(&t, data, &set, &tmp, What { private: true, traces: false })
    });
    let w = match made {
        Ok(w) => w,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
    };
    let same = last.is_some_and(|l| l.hash == w.hash)
        && copies(data).iter().any(|x| x.kind == CopyKind::Daily);
    if same {
        std::fs::remove_file(&tmp)?;
    } else {
        std::fs::rename(
            &tmp,
            dir(data).join(format!("{}.{EXTENSION}", copy_name(CopyKind::Daily))),
        )?;
    }
    let j = serde_json::to_string(&LastDaily { at: now, hash: w.hash })?;
    app.db.write_sync(|c| crate::db::meta_set(c, LAST, &j))?;
    prune(data, now);
    Ok(!same)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_stay_unique_and_short() {
        let taken: HashSet<String> = ["amy", "amy 2", &"x".repeat(24)].map(String::from).into();
        assert_eq!(
            (free_name("Bob", &taken).as_str(), free_name("Amy", &taken).as_str()),
            ("Bob", "Amy 3")
        );
        assert_eq!(free_name(&"x".repeat(24), &taken), format!("{} 2", "x".repeat(22)));
    }
    #[test]
    fn settings_leave_secrets_and_machine_parts_out() {
        let mut a = AppSettings::for_scenario(Scenario::Personal, "/a".into());
        a.models.compute_hosts = vec![ComputeHost {
            id: String::new(),
            url: "http://h".into(),
            name: "h".into(),
            token: "SECRET-1".into(),
        }];
        a.network.ice_servers = vec![IceServer {
            urls: vec!["turn:t".into()],
            username: Some("u".into()),
            credential: Some("SECRET-2".into()),
        }];
        a.import.proxy = Some("http://u:SECRET-3@p:1".into());
        a.import.cookies_file = Some("/home/SECRET-4".into());
        (a.party.fair_queue, a.audio.master, a.network.port) = (true, 0.4, 9999);
        let v = public_settings(&a).unwrap();
        assert!(!v.to_string().contains("SECRET"), "{v}");
        let now = AppSettings::for_scenario(Scenario::Personal, "/b".into());
        let b = overlay(&now, &v, Take { portable: true, ..Default::default() }).unwrap();
        assert_eq!(changes(&now, &b).unwrap(), ["party.fair_queue"]);
        let b = overlay(&now, &v, Take { portable: true, machine: true, network: false }).unwrap();
        assert_eq!(changes(&now, &b).unwrap(), ["audio.master", "party.fair_queue"]);
        assert_eq!(
            overlay(&now, &v, Take { portable: true, machine: true, network: true })
                .unwrap()
                .network
                .port,
            9999
        );
        // 自己的密碼留著；看不懂的一段略過，其他照常
        let mut v = v;
        v["party"]["show_result_ms"] = serde_json::json!("x");
        v["difficulty"] = serde_json::json!("hard");
        let b = overlay(&a, &v, Take { portable: true, machine: true, network: true }).unwrap();
        assert_eq!(
            (b.difficulty, &b.models.compute_hosts, &b.network.ice_servers),
            (Difficulty::Hard, &a.models.compute_hosts, &a.network.ice_servers)
        );
        // 網路路徑不碰
        assert!(
            !local_dir(&serde_json::json!("\\\\host\\share"))
                && !local_dir(&serde_json::json!("//host/share"))
        );
        assert!(local_dir(&serde_json::json!(std::env::temp_dir())));
    }
}
