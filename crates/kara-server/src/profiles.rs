//! 帳號、登入憑證、PIN。
use crate::{
    db::{Db, enum_parse, enum_str},
    error::{ApiResult, AppError},
    util::{hex, new_id, now_ms, random_bytes, sha256_hex},
};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use kara_core::*;
use rusqlite::{Connection, OptionalExtension, Row, params};

const DAY: f64 = 86_400_000.0;
pub const MEMBER_SESSION_MS: f64 = 90.0 * DAY;
pub const GUEST_SESSION_MS: f64 = DAY;

const COLS: &str = "id,name,role,pin_hash IS NOT NULL,avatar,banner,bio,title,card,level,created_at,last_seen_at,pending";
pub fn default_card(seed: &str) -> ProfileCard {
    const COLORS: [&str; 8] =
        ["#9ccaff", "#ffc9d6", "#ffd99c", "#b8e0c8", "#d3c4ff", "#ffb89e", "#a8dfe8", "#d9d9d9"];
    let i = seed.bytes().fold(0usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize))
        % COLORS.len();
    ProfileCard {
        layout: CardLayout::Banner,
        color: COLORS[i].into(),
        pattern: "plain".into(),
        badges: vec![],
        favorite_song: None,
    }
}
fn row(r: &Row) -> rusqlite::Result<Profile> {
    let id: String = r.get(0)?;
    let card: String = r.get(8)?;
    // 等待核准的帳號在資料庫裡已經是成員（名稱保留、不會被當成過期訪客清掉），對外一律是訪客。
    let pending: bool = r.get(12)?;
    Ok(Profile {
        role: enum_parse(&r.get::<_, String>(2)?).filter(|_| !pending).unwrap_or(Role::Guest),
        card: serde_json::from_str(&card).unwrap_or_else(|_| default_card(&id)),
        name: r.get(1)?,
        has_pin: r.get(3)?,
        pending,
        avatar: r.get(4)?,
        banner: r.get(5)?,
        bio: r.get(6)?,
        title: r.get(7)?,
        level: r.get(9)?,
        created_at: r.get(10)?,
        last_seen_at: r.get(11)?,
        queue_limit: None,
        id,
    })
}
pub fn get(c: &Connection, id: &str) -> ApiResult<Option<Profile>> {
    Ok(c.query_row(&format!("SELECT {COLS} FROM profiles WHERE id=?1"), [id], row).optional()?)
}
pub fn need(c: &Connection, id: &str) -> ApiResult<Profile> {
    get(c, id)?.ok_or_else(|| AppError::not_found("profile"))
}
/// 有自己待唱上限的帳號。平常讀取的 `Profile` 不含這個值，只有給房主的回應才填。
pub fn queue_limits(c: &Connection) -> ApiResult<std::collections::HashMap<Id, u32>> {
    Ok(c.prepare("SELECT id,queue_limit FROM profiles WHERE queue_limit IS NOT NULL")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?)
}
pub fn list(c: &Connection) -> ApiResult<Vec<Profile>> {
    let mut s = c.prepare_cached(&format!("SELECT {COLS} FROM profiles WHERE role!='guest' ORDER BY last_seen_at IS NULL, last_seen_at DESC, name"))?;
    Ok(s.query_map([], row)?.collect::<Result<_, _>>()?)
}
pub fn owner_exists(c: &Connection) -> ApiResult<bool> {
    Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM profiles WHERE role='owner')", [], |r| r.get(0))?)
}

pub fn name_ok(name: &str) -> ApiResult<String> {
    let n = crate::util::clean_text(name, 24);
    if n.is_empty() { Err(AppError::invalid("name must be 1-24 characters")) } else { Ok(n) }
}
/// 擁有者的 PIN 至少要幾個字，才能讓其他裝置連線。
pub const OWNER_PIN: usize = 6;
#[derive(Clone, PartialEq)]
pub struct Pin {
    hash: String,
    /** 夠長，可以給擁有者用 */
    pub long: bool,
}
pub fn is_long(pin: &str) -> bool {
    pin.chars().count() >= OWNER_PIN
}
pub fn too_short() -> AppError {
    AppError::new(
        ErrorCode::PinTooShort,
        "the owner needs a PIN of 6 or more characters when other devices can connect",
    )
}
pub fn hash_pin(pin: &str) -> ApiResult<Pin> {
    if !(4..=32).contains(&pin.chars().count()) || pin.chars().any(char::is_control) {
        return Err(AppError::invalid("pin must be 4-32 characters"));
    }
    let salt = SaltString::encode_b64(&random_bytes::<16>()).map_err(AppError::internal)?;
    Ok(Pin {
        hash: Argon2::default()
            .hash_password(pin.as_bytes(), &salt)
            .map_err(AppError::internal)?
            .to_string(),
        long: is_long(pin),
    })
}
pub fn check_pin(hash: &str, pin: &str) -> bool {
    pin.len() <= 128
        && PasswordHash::new(hash)
            .is_ok_and(|h| Argon2::default().verify_password(pin.as_bytes(), &h).is_ok())
}
pub fn pin_hash(c: &Connection, id: &str) -> ApiResult<Option<String>> {
    Ok(c.query_row("SELECT pin_hash FROM profiles WHERE id=?1", [id], |r| r.get(0))
        .optional()?
        .flatten())
}
/// 有 PIN 但是太短的擁有者。
pub fn short_owner_pin(c: &Connection) -> ApiResult<bool> {
    Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM profiles WHERE role='owner' AND pin_hash IS NOT NULL AND pin_long=0)", [], |r| r.get(0))?)
}
pub fn pin_long(c: &Connection, id: &str) -> ApiResult<bool> {
    Ok(c.query_row("SELECT pin_long FROM profiles WHERE id=?1", [id], |r| r.get(0))
        .optional()?
        .unwrap_or(false))
}
/// 換掉或清除 PIN，並讓其他裝置與所有 API 憑證失效。回傳失效憑證的雜湊，由呼叫者中斷連線。
pub fn set_pin(
    c: &Connection,
    id: &str,
    pin: Option<Pin>,
    keep: Option<&str>,
) -> ApiResult<Vec<String>> {
    let (hash, long) = pin.map_or((None, false), |p| (Some(p.hash), p.long));
    c.execute("UPDATE profiles SET pin_hash=?2,pin_long=?3 WHERE id=?1", params![id, hash, long])?;
    // 知道舊 PIN 的裝置不再有自己的登入額度。
    c.execute("DELETE FROM devices WHERE profile_id=?1", [id])?;
    c.execute("DELETE FROM pin_locks WHERE profile_id=?1", [id])?;
    let mut gone: Vec<String> = c.prepare("DELETE FROM sessions WHERE profile_id=?1 AND token_hash IS NOT ?2 RETURNING token_hash")?.query_map(params![id, keep], |r| r.get(0))?.collect::<Result<_, _>>()?;
    gone.extend(
        c.prepare("DELETE FROM api_tokens WHERE profile_id=?1 RETURNING token_hash")?
            .query_map([id], |r| r.get(0))?
            .collect::<Result<Vec<String>, _>>()?,
    );
    Ok(gone)
}
/// 這個人所有登入與 API 憑證的雜湊。
pub fn credentials(c: &Connection, id: &str) -> ApiResult<Vec<String>> {
    Ok(c.prepare("SELECT token_hash FROM sessions WHERE profile_id=?1 UNION ALL SELECT token_hash FROM api_tokens WHERE profile_id=?1")?.query_map([id], |r| r.get(0))?.collect::<Result<_, _>>()?)
}
/// 以憑證的雜湊重新讀取是誰。憑證已撤銷、過期，或 API 已關閉時是 None。
pub async fn by_hash(
    app: &crate::state::App,
    hash: &str,
) -> ApiResult<Option<(Profile, Option<Scope>)>> {
    let (h, now, api) = (hash.to_string(), now_ms(), app.settings().features.public_api);
    app.db.read(move |c| {
        if let Some(id) = c.query_row("SELECT profile_id FROM sessions WHERE token_hash=?1 AND expires_at>?2", params![h, now], |r| r.get::<_, Id>(0)).optional()? { return Ok(get(c, &id)?.map(|p| (p, None))); }
        if !api { return Ok(None); }
        let r = c.query_row("SELECT profile_id,scope FROM api_tokens WHERE token_hash=?1 AND (expires_at IS NULL OR expires_at>?2)", params![h, now], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?))).optional()?;
        let Some((id, scope)) = r else { return Ok(None) };
        Ok(get(c, &id)?.map(|mut p| { if p.role == Role::Owner { p.role = Role::Member; } (p, Some(crate::db::enum_parse(&scope).unwrap_or(Scope::Read))) }))
    }).await
}

// ---- 猜 PIN 的總量。存在資料庫，重新啟動不會歸零 ----
/// 沒登入過的裝置合計可以錯幾次；之後每次都要等，時間加倍，最長一天。
const FREE_TRIES: i32 = 10;
/// 猜測前先記一次。回傳 Err 代表鎖定中。家裡與外部分開計算，外面的人不能讓家裡的新裝置登不進來。
pub fn count_try(c: &Connection, id: &str, place: &str) -> ApiResult<()> {
    let now = now_ms();
    let old: Option<(i32, f64, f64)> = c
        .query_row(
            "SELECT tries,last_at,until FROM pin_locks WHERE profile_id=?1 AND place=?2",
            [id, place],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    if let Some((_, _, until)) = old
        && until > now
    {
        return Err(AppError::new(
            ErrorCode::RateLimited,
            format!("locked for {:.0} seconds", (until - now) / 1000.0 + 1.0),
        ));
    }
    let tries = old.filter(|o| now - o.1 < 7.0 * DAY).map_or(1, |o| o.0.saturating_add(1));
    let wait =
        if tries < FREE_TRIES { 0.0 } else { (60_000.0 * 2f64.powi(tries - FREE_TRIES)).min(DAY) };
    c.execute("INSERT OR REPLACE INTO pin_locks(profile_id,place,tries,last_at,until) VALUES(?1,?2,?3,?4,?5)", params![id, place, tries, now, now + wait])?;
    Ok(())
}
pub fn clear_tries(c: &Connection, id: &str, place: &str) -> ApiResult<()> {
    c.execute("DELETE FROM pin_locks WHERE profile_id=?1 AND place=?2", [id, place])?;
    Ok(())
}
/// 以訪客身分加入過的裝置。大家共用一個位址時（例如純 TCP 通道），它們有自己的額度。
pub fn known_visitor(c: &Connection, device: &str) -> ApiResult<bool> {
    Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM visitors WHERE hash=?1)", [device], |r| r.get(0))?)
}
pub fn remember_visitor(c: &Connection, device: &str) -> ApiResult<()> {
    c.execute(
        "INSERT OR REPLACE INTO visitors(hash,last_used_at) VALUES(?1,?2)",
        params![device, now_ms()],
    )?;
    c.execute("DELETE FROM visitors WHERE last_used_at<?1 OR hash NOT IN (SELECT hash FROM visitors ORDER BY last_used_at DESC LIMIT 5000)", [now_ms() - 90.0 * DAY])?;
    Ok(())
}
/// 給本人看的失敗次數，直到他確認為止。
pub fn note_failure(c: &Connection, id: &str) -> ApiResult<()> {
    c.execute(
        "UPDATE profiles SET failed_count=failed_count+1,failed_at=?2 WHERE id=?1",
        params![id, now_ms()],
    )?;
    Ok(())
}
/// 登入成功過的裝置有自己的額度，別人把總量用完也不會擋住本人。
pub fn known_device(c: &Connection, id: &str, device: &str) -> ApiResult<bool> {
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM devices WHERE profile_id=?1 AND hash=?2)",
        [id, device],
        |r| r.get(0),
    )?)
}
pub fn remember_device(c: &Connection, id: &str, device: &str) -> ApiResult<()> {
    c.execute(
        "INSERT OR REPLACE INTO devices(profile_id,hash,last_used_at) VALUES(?1,?2,?3)",
        params![id, device, now_ms()],
    )?;
    c.execute("DELETE FROM devices WHERE profile_id=?1 AND hash NOT IN (SELECT hash FROM devices WHERE profile_id=?1 ORDER BY last_used_at DESC LIMIT 30)", [id])?;
    Ok(())
}
/// 房主核准。
pub fn set_pending(c: &Connection, id: &str, on: bool) -> ApiResult<Profile> {
    c.execute("UPDATE profiles SET pending=?2 WHERE id=?1", params![id, on])?;
    need(c, id)
}
pub fn create(c: &Connection, name: &str, role: Role, pin: Option<Pin>) -> ApiResult<Profile> {
    let id = new_id();
    if role != Role::Guest && name_taken(c, name, &id)? {
        return Err(AppError::conflict("name already in use"));
    }
    let now = now_ms();
    let long = pin.as_ref().is_some_and(|p| p.long);
    c.execute("INSERT INTO profiles(id,name,role,pin_hash,card,singer,created_at,last_seen_at,pin_long) VALUES(?1,?2,?3,?4,?5,?6,?7,?7,?8)",
        params![id, name, enum_str(&role), pin.map(|p| p.hash), serde_json::to_string(&default_card(&id))?, serde_json::to_string(&SingerPrefs::default())?, now, long])?;
    need(c, &id)
}
/// 剛建立的帳號或訪客採用房主設定的初始值。
pub fn first_prefs(c: &Connection, id: &str, d: &SingerDefaults) -> ApiResult<()> {
    let s = SingerPrefs { guide_level: d.guide_level, fill_in: d.fill_in, ..Default::default() };
    c.execute(
        "UPDATE profiles SET singer=?2 WHERE id=?1",
        params![id, serde_json::to_string(&s)?],
    )?;
    Ok(())
}
/// 一台主機同時保留幾位沒有登入的訪客。
pub const LOCAL_GUESTS: usize = 24;
/// 在主機上加入的訪客，最近唱過的在前。
pub fn local_guests(c: &Connection) -> ApiResult<Vec<Profile>> {
    let mut s = c.prepare(&format!("SELECT {COLS} FROM profiles WHERE role='guest' AND local_guest=1 AND COALESCE(last_seen_at,created_at)>=?1 ORDER BY last_seen_at DESC,id DESC"))?;
    Ok(s.query_map([now_ms() - GUEST_SESSION_MS], row)?.collect::<Result<_, _>>()?)
}
/// 不發憑證，所以沒有人能以他的身分登入。
pub fn add_local_guest(
    c: &Connection,
    name: Option<String>,
    locale: &str,
    d: &SingerDefaults,
) -> ApiResult<Profile> {
    if local_guests(c)?.len() >= LOCAL_GUESTS {
        return Err(AppError::conflict("too many guests on this host"));
    }
    let name = match name {
        Some(n) => n,
        None => guest_name(c, locale)?,
    };
    let p = create(c, &name, Role::Guest, None)?;
    first_prefs(c, &p.id, d)?;
    c.execute("UPDATE profiles SET local_guest=1 WHERE id=?1", [&p.id])?;
    Ok(p)
}
/// 被選為歌手或唱完一首都算使用，24 小時從這時重新計算。
pub fn touch_local_guest(c: &Connection, id: &str) -> ApiResult<()> {
    c.execute(
        "UPDATE profiles SET last_seen_at=?2 WHERE id=?1 AND local_guest=1",
        params![id, now_ms()],
    )?;
    Ok(())
}
/// 沒填名稱的訪客：「訪客 1」「訪客 2」…，依加入的人使用的語言，用還沒有人使用的最小號碼，不論對方是訪客還是成員。
pub fn guest_name(c: &Connection, locale: &str) -> ApiResult<String> {
    let l = locale.to_lowercase();
    let label = match l.get(..2) {
        Some("zh") if ["hans", "-cn", "-sg"].iter().any(|x| l.contains(x)) => "访客",
        Some("zh") => "訪客",
        Some("ja") => "ゲスト",
        _ => "Guest",
    };
    let used: std::collections::HashSet<String> = c
        .prepare("SELECT lower(name) FROM profiles WHERE name LIKE ?1")?
        .query_map([format!("{label} %")], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    Ok((1..)
        .map(|n| format!("{label} {n}"))
        .find(|n| !used.contains(&n.to_lowercase()))
        .unwrap_or_default())
}
pub fn name_taken(c: &Connection, name: &str, except: &str) -> ApiResult<bool> {
    Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM profiles WHERE role!='guest' AND name=?1 COLLATE NOCASE AND id!=?2)", [name, except], |r| r.get(0))?)
}
/// 訪客轉成員：沿用同一個 id，這次的成績、最愛、徽章都保留。
pub fn promote_guest(c: &Connection, id: &str, name: &str, pin: Option<Pin>) -> ApiResult<Profile> {
    if name_taken(c, name, id)? {
        return Err(AppError::conflict("name already in use"));
    }
    let long = pin.as_ref().is_some_and(|p| p.long);
    let n = c.execute("UPDATE profiles SET role='member', name=?2, pin_hash=?3, pin_long=?4 WHERE id=?1 AND role='guest'", params![id, name, pin.map(|p| p.hash), long])?;
    if n == 0 {
        return Err(AppError::conflict("profile is not a guest"));
    }
    c.execute(
        "UPDATE sessions SET expires_at=?2 WHERE profile_id=?1",
        params![id, now_ms() + MEMBER_SESSION_MS],
    )?;
    need(c, id)
}

fn session_life(p: &Profile) -> f64 {
    if p.role == Role::Guest && !p.pending { GUEST_SESSION_MS } else { MEMBER_SESSION_MS }
}
/// 建立登入憑證。資料庫只存雜湊，原文只回傳這一次。
pub fn issue_token(c: &Connection, profile: &Profile) -> ApiResult<String> {
    let token = hex(&random_bytes::<32>());
    let now = now_ms();
    let life = session_life(profile);
    c.execute("INSERT INTO sessions(token_hash,profile_id,created_at,last_used_at,expires_at) VALUES(?1,?2,?3,?3,?4)", params![sha256_hex(token.as_bytes()), profile.id, now, now + life])?;
    c.execute("UPDATE profiles SET last_seen_at=?2 WHERE id=?1", params![profile.id, now])?;
    // 每人最多保留 30 個登入。
    c.execute("DELETE FROM sessions WHERE profile_id=?1 AND token_hash NOT IN (SELECT token_hash FROM sessions WHERE profile_id=?1 ORDER BY last_used_at DESC LIMIT 30)", [&profile.id])?;
    Ok(token)
}
/// 給其他程式用的憑證能做什麼。擁有者的權限一律不給。
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /** 只能讀取與觀看 */
    Read,
    /** 成員能做的事 */
    Control,
}
/// 憑證對應的人。`scope` 有值時是 API 憑證，不是登入。
pub struct Found {
    pub profile: Profile,
    pub hash: String,
    pub scope: Option<Scope>,
}
pub async fn authenticate(app: &crate::state::App, token: &str) -> ApiResult<Option<Found>> {
    if let Some((profile, hash)) = session(&app.db, token).await? {
        return Ok(Some(Found { profile, hash, scope: None }));
    }
    if !token.starts_with(API_PREFIX) {
        return Ok(None);
    }
    if !app.settings().features.public_api {
        return Err(AppError::disabled("public_api"));
    }
    let hash = sha256_hex(token.as_bytes());
    let (h, now) = (hash.clone(), now_ms());
    let hit = app.db.read(move |c| {
        let r: Option<(Id, String, Option<f64>)> = c.prepare_cached("SELECT profile_id,scope,last_used_at FROM api_tokens WHERE token_hash=?1 AND (expires_at IS NULL OR expires_at>?2)")?.query_row(params![h, now], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
        Ok(match r { Some((id, s, used)) => get(c, &id)?.map(|p| (p, crate::db::enum_parse(&s).unwrap_or(Scope::Read), used)), None => None })
    }).await?;
    let Some((mut profile, scope, used)) = hit else { return Ok(None) };
    if used.is_none_or(|u| now - u > 60_000.0) {
        let h = hash.clone();
        app.db
            .write(move |c| {
                Ok(c.execute(
                    "UPDATE api_tokens SET last_used_at=?2 WHERE token_hash=?1",
                    params![h, now],
                )?)
            })
            .await?;
    }
    if profile.role == Role::Owner {
        profile.role = Role::Member;
    }
    Ok(Some(Found { profile, hash, scope: Some(scope) }))
}
pub const API_PREFIX: &str = "kara_";
/// 驗證登入並順延期限（最多每 5 分鐘寫一次）。
async fn session(db: &Db, token: &str) -> ApiResult<Option<(Profile, String)>> {
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(None);
    }
    let hash = sha256_hex(token.as_bytes());
    let h = hash.clone();
    let now = now_ms();
    let found = db.read(move |c| {
        let hit: Option<(String, f64)> = c.prepare_cached("SELECT profile_id,last_used_at FROM sessions WHERE token_hash=?1 AND expires_at>?2")?.query_row(params![h, now], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        Ok(match hit { Some((id, used)) => get(c, &id)?.map(|p| (p, used)), None => None })
    }).await?;
    let Some((profile, used)) = found else { return Ok(None) };
    if now - used > 300_000.0 {
        let (h, id, life) = (hash.clone(), profile.id.clone(), session_life(&profile));
        db.write(move |c| {
            c.execute(
                "UPDATE sessions SET last_used_at=?2, expires_at=?3 WHERE token_hash=?1",
                params![h, now, now + life],
            )?;
            c.execute("UPDATE profiles SET last_seen_at=?2 WHERE id=?1", params![id, now])?;
            Ok(())
        })
        .await?;
    }
    Ok(Some((profile, hash)))
}
/// 清掉過期登入，以及沒有有效登入的訪客。
pub fn purge(c: &Connection) -> ApiResult<()> {
    let now = now_ms();
    c.execute("DELETE FROM sessions WHERE expires_at<=?1", [now])?;
    c.execute("DELETE FROM profiles WHERE role='guest' AND COALESCE(last_seen_at,created_at)<?1 AND NOT EXISTS(SELECT 1 FROM sessions s WHERE s.profile_id=profiles.id)", [now - GUEST_SESSION_MS])?;
    Ok(())
}

/// 所有人自己的麥克風效果，啟動時載入。
pub fn all_fx(c: &Connection) -> ApiResult<Vec<(Id, VoiceFx)>> {
    let mut s = c.prepare("SELECT id,singer FROM profiles")?;
    let rows = s
        .query_map([], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?
        .collect::<Result<Vec<(Id, String)>, _>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, j)| {
            Some((id, serde_json::from_str::<SingerPrefs>(&j).ok()?.fx?.clamped()))
        })
        .collect())
}
pub fn set_fx(c: &Connection, id: &str, fx: VoiceFx) -> ApiResult<()> {
    use rusqlite::OptionalExtension;
    let Some(j) = c
        .query_row("SELECT singer FROM profiles WHERE id=?1", [id], |r| r.get::<_, String>(0))
        .optional()?
    else {
        return Ok(());
    };
    let s = SingerPrefs { fx: Some(fx), ..serde_json::from_str(&j).unwrap_or_default() };
    c.execute(
        "UPDATE profiles SET singer=?2 WHERE id=?1",
        params![id, serde_json::to_string(&s)?],
    )?;
    Ok(())
}

pub fn me(c: &Connection, id: &str, default_ui: &UiPrefs) -> ApiResult<Me> {
    let profile = need(c, id)?;
    let (singer, ui, long, count, last_at): (String, Option<String>, bool, u32, Option<f64>) = c
        .query_row(
            "SELECT singer,ui,pin_long,failed_count,failed_at FROM profiles WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;
    let mut s = c.prepare_cached(
        "SELECT song_id FROM favorites WHERE profile_id=?1 ORDER BY created_at DESC",
    )?;
    let favorites = s.query_map([id], |r| r.get(0))?.collect::<Result<_, _>>()?;
    let pin_weak = profile.role == Role::Owner && profile.has_pin && !long;
    Ok(Me {
        profile,
        singer: serde_json::from_str(&singer).unwrap_or_default(),
        ui: ui.and_then(|u| serde_json::from_str(&u).ok()).unwrap_or_else(|| default_ui.clone()),
        favorites,
        failed_logins: last_at.filter(|_| count > 0).map(|last_at| FailedLogins { count, last_at }),
        pin_weak,
    })
}
/// 忘記 PIN 時由主機命令列呼叫。
pub fn reset_owner_pin(c: &Connection) -> ApiResult<usize> {
    let owners: Vec<Id> = c
        .prepare("SELECT id FROM profiles WHERE role='owner'")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for id in &owners {
        set_pin(c, id, None, None)?;
    }
    Ok(owners.len())
}
