use super::{Body, Q};
use crate::{
    badges as badge,
    error::{ApiResult, AppError},
    files, images,
    library::{self, Page, paging},
    performances, profiles,
    security::{Auth, COOKIE},
    settings,
    state::{App, AppState},
    util::{clean_text, is_color, now_ms, sha256_hex, spoken},
};
use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use kara_core::*;
use rusqlite::params;
use serde_json::{Value, json};

#[derive(serde::Serialize)]
pub struct Login {
    pub token: String,
    pub me: Me,
}

fn cookie(token: &str, days: u32, secure: bool) -> HeaderValue {
    let s = format!(
        "{COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}{}",
        days * 86_400,
        if secure { "; Secure" } else { "" }
    );
    HeaderValue::from_str(&s).unwrap_or(HeaderValue::from_static(""))
}
/// Recognizes devices that have signed in; only used to decide the quota of PIN attempts and cannot
/// be used to sign in.
const DEVICE: &str = "kara_device";
fn device_of(h: &HeaderMap) -> Option<String> {
    let v = h
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|p| p.trim().strip_prefix(DEVICE)?.strip_prefix('=').map(str::to_string))?;
    (v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit())).then_some(v)
}
/// Secure is added only when going through the public URL (reverse proxy): the local network offers
/// both http and https, and a Secure cookie would make signing in over http impossible.
fn proxied(app: &App, auth: &Auth) -> bool {
    auth.peer.tunnel
        || auth.peer.secure
            && app.settings().network.public_url.as_deref().is_some_and(|u| u.starts_with("https"))
}
/// The short PIN reminder is only needed when other devices can connect.
fn shown(app: &App, mut me: Me) -> Me {
    me.pin_weak &= app.reachable(&app.settings().network);
    me.profile.queue_limit = app.voices.limit(&me.profile.id);
    me
}
/// Sign-in succeeded: remember this device.
async fn trust_device(app: &App, h: &HeaderMap, id: &str) -> ApiResult<String> {
    let raw = device_of(h).unwrap_or_else(|| crate::util::hex(&crate::util::random_bytes::<32>()));
    let (id, hash) = (id.to_string(), sha256_hex(raw.as_bytes()));
    app.db.write(move |c| profiles::remember_device(c, &id, &hash)).await?;
    Ok(raw)
}
fn add_device(app: &App, auth: &Auth, r: &mut Response, raw: &str) {
    let s = format!(
        "{DEVICE}={raw}; Path=/api/v1; HttpOnly; SameSite=Lax; Max-Age={}{}",
        400 * 86_400,
        if proxied(app, auth) { "; Secure" } else { "" }
    );
    if let Ok(v) = HeaderValue::from_str(&s) {
        r.headers_mut().append(header::SET_COOKIE, v);
    }
}
pub fn respond(
    app: &App,
    auth: &Auth,
    token: String,
    me: Me,
    status: StatusCode,
    set_cookie: bool,
) -> Response {
    let me = shown(app, me);
    let days = if me.profile.role == Role::Guest && !me.profile.pending { 1 } else { 90 };
    let c = cookie(&token, days, proxied(app, auth));
    let mut r = (status, Json(Login { token, me })).into_response();
    if set_cookie {
        r.headers_mut().append(header::SET_COOKIE, c);
    }
    r
}
async fn hash(pin: Option<String>) -> ApiResult<Option<profiles::Pin>> {
    let Some(p) = pin.filter(|p| !p.is_empty()) else { return Ok(None) };
    tokio::task::spawn_blocking(move || profiles::hash_pin(&p).map(Some))
        .await
        .map_err(AppError::internal)?
}

/// The profile picker needs no sign-in, so without one the bio and last-seen time are not given
/// out.
pub async fn list(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Vec<Profile>>> {
    let mut v = app.db.read(profiles::list).await?;
    if auth.role() == Some(Role::Owner) {
        for p in &mut v {
            p.queue_limit = app.voices.limit(&p.id);
        }
    }
    if auth.reader().is_err() {
        for p in &mut v {
            p.bio.clear();
            p.last_seen_at = None;
            p.card.favorite_song = None;
        }
    }
    Ok(Json(v))
}
#[derive(serde::Deserialize)]
pub struct NewProfile {
    name: String,
    pin: Option<String>,
    avatar: Option<String>,
    /** Room code; required when not on the same network and not joined yet. */
    #[serde(default)]
    room: Option<String>,
}
/// Creates a member. When a guest calls this with their credential, they are converted to a member
/// in place and keep the scores from this session.
pub async fn create(
    State(app): State<AppState>,
    auth: Auth,
    headers: HeaderMap,
    Body(b): Body<NewProfile>,
) -> ApiResult<Response> {
    let s = app.settings();
    if !s.setup_done {
        return Err(AppError::conflict("finish setup first"));
    }
    let staff = matches!(auth.role(), Some(Role::Owner | Role::Member));
    if !s.features.accounts && auth.role() != Some(Role::Owner) {
        return Err(AppError::disabled("accounts"));
    }
    // Registering from outside requires the room code just like joining as a guest; a guest who has
    // already joined does not need to enter it again.
    if auth.peer.outside() && !staff {
        if auth.profile.is_none() {
            need_room(&app, &auth, None, b.room.as_deref())?;
        }
        // An account without a PIN cannot sign in from outside, so there would be no way back after
        // switching devices.
        if b.pin.as_deref().is_none_or(str::is_empty) {
            return Err(AppError::invalid("a PIN is required outside the network"));
        }
    }
    // A shared address does not show who is who, so be more lenient, or a few people would use up
    // everyone's quota.
    if !auth.peer.local {
        app.limiter.check(
            &format!("signup:{}", auth.peer.key()),
            if auth.peer.shared { 60 } else { 10 },
            3600.0,
        )?;
    }
    let name = profiles::name_ok(&b.name)?;
    let avatar = match b.avatar {
        Some(a) => Some(images::avatar_input(a).await?),
        None => None,
    };
    let pin = hash(b.pin).await?;
    let guest = auth.profile.as_ref().filter(|p| p.role == Role::Guest).map(|p| p.id.clone());
    let (ui, first) = (s.ui.clone(), s.party.singer_defaults.clone());
    let wait = s.features.approve_accounts && auth.role() != Some(Role::Owner);
    let (token, me) = app
        .db
        .write(move |c| {
            let p = match &guest {
                Some(id) => profiles::promote_guest(c, id, &name, pin)?,
                None => {
                    let p = profiles::create(c, &name, Role::Member, pin)?;
                    profiles::first_prefs(c, &p.id, &first)?;
                    p
                }
            };
            let p = if wait { profiles::set_pending(c, &p.id, true)? } else { p };
            Ok((profiles::issue_token(c, &p)?, profiles::me(c, &p.id, &ui)?))
        })
        .await?;
    let mut me = me;
    match avatar {
        Some(images::Avatar::Preset(a)) => {
            me.profile = set_image(&app, &me.profile.id, "avatar", Some(a)).await?
        }
        Some(images::Avatar::Image(b)) => {
            me.profile = store_image(&app, &me.profile.id, "avatar", b).await?
        }
        None => {}
    }
    app.profile_changed(&me.profile);
    let device =
        if staff { None } else { Some(trust_device(&app, &headers, &me.profile.id).await?) };
    // When a signed-in member creates an account for someone else, do not sign themselves out.
    let mut r = respond(&app, &auth, token, me, StatusCode::CREATED, !staff);
    if let Some(d) = device {
        add_device(&app, &auth, &mut r, &d);
    }
    Ok(r)
}

#[derive(serde::Deserialize)]
pub struct LoginBody {
    profile_id: Id,
    pin: Option<String>,
}
pub async fn login(
    State(app): State<AppState>,
    auth: Auth,
    headers: HeaderMap,
    Body(b): Body<LoginBody>,
) -> ApiResult<Response> {
    let id = b.profile_id.clone();
    let device = device_of(&headers).map(|d| sha256_hex(d.as_bytes()));
    let d = device.clone();
    let (p, stored, known) = app
        .db
        .read(move |c| {
            Ok((
                profiles::need(c, &id)?,
                profiles::pin_hash(c, &id)?,
                match &d {
                    Some(d) => profiles::known_device(c, &id, d)?,
                    None => false,
                },
            ))
        })
        .await?;
    if p.role == Role::Guest && !p.pending {
        return Err(AppError::not_found("profile"));
    }
    match stored {
        Some(h) => {
            // Devices that have signed in have their own quota, unaffected by other people's
            // guesses.
            let key = match device.filter(|_| known) {
                Some(d) => format!("pin:{}:device:{d}", p.id),
                None => format!("pin:{}:{}", p.id, auth.peer.key()),
            };
            let Some(pin) = b.pin.filter(|p| !p.is_empty()) else {
                return Err(AppError::new(ErrorCode::Unauthorized, "pin required"));
            };
            // Count first and then compare, so that many simultaneous requests gain no extra
            // guesses. There is also a total limit across changing addresses, separate for home and
            // outside; the host itself and devices that have signed in are not counted.
            app.limiter.attempt(&key)?;
            let total = !known && !auth.peer.local;
            let place = if auth.peer.lan { "home" } else { "outside" };
            if total {
                let id = p.id.clone();
                app.db.write(move |c| profiles::count_try(c, &id, place)).await?;
            }
            let (long, id) = (profiles::is_long(&pin), p.id.clone());
            if !tokio::task::spawn_blocking(move || profiles::check_pin(&h, &pin))
                .await
                .map_err(AppError::internal)?
            {
                app.db.write(move |c| profiles::note_failure(c, &id)).await?;
                return Err(AppError::new(ErrorCode::Unauthorized, "wrong pin"));
            }
            app.limiter.succeed(&key);
            app.db
                .write(move |c| {
                    // Older versions did not record the length; fill it in at sign-in.
                    c.execute("UPDATE profiles SET pin_long=?2 WHERE id=?1", params![id, long])?;
                    if total {
                        profiles::clear_tries(c, &id, place)?;
                    }
                    Ok(())
                })
                .await?;
        }
        None if p.role == Role::Owner && !auth.peer.local => {
            return Err(AppError::forbidden("the owner needs a PIN to log in from another device"));
        }
        None if !auth.peer.local && !auth.peer.lan => {
            return Err(AppError::forbidden("a PIN is required to log in from the internet"));
        }
        None => {}
    }
    let ui = app.settings().ui.clone();
    let raw = trust_device(&app, &headers, &p.id).await?;
    let (token, me) = app
        .db
        .write(move |c| Ok((profiles::issue_token(c, &p)?, profiles::me(c, &p.id, &ui)?)))
        .await?;
    let mut r = respond(&app, &auth, token, me, StatusCode::OK, true);
    add_device(&app, &auth, &mut r, &raw);
    Ok(r)
}
#[derive(serde::Deserialize)]
pub struct GuestBody {
    /** When not filled in, a name is assigned in order, see `profiles::guest_name`. */
    name: Option<String>,
    /** Room code; required when not on the same network. */
    #[serde(default)]
    room: Option<String>,
}
#[derive(serde::Deserialize)]
pub struct GuestQuery {
    room: Option<String>,
}
/// Whether one may join as a guest. Returns a device that has joined before.
async fn admit(
    app: &AppState,
    auth: &Auth,
    headers: &HeaderMap,
    room: Option<&str>,
) -> ApiResult<Option<String>> {
    if !app.settings().features.guests {
        return Err(AppError::disabled("guests"));
    }
    let hash = device_of(headers).map(|d| sha256_hex(d.as_bytes()));
    let known = match hash.clone() {
        Some(h) => app.db.read(move |c| profiles::known_visitor(c, &h)).await?,
        None => false,
    };
    let known = hash.filter(|_| known);
    if auth.peer.outside() {
        need_room(app, auth, known.as_deref(), room)?;
    }
    Ok(known)
}
/// People joining from outside must know the room code.
fn need_room(app: &App, auth: &Auth, device: Option<&str>, room: Option<&str>) -> ApiResult<()> {
    let ok = match room.map(str::trim).filter(|r| !r.is_empty()) {
        Some(r) => app.room_by_code(&auth.peer, None, device, r)?.is_some(),
        None => false,
    };
    if ok {
        Ok(())
    } else {
        Err(AppError::new(ErrorCode::RoomCodeRequired, "people from outside need the room code"))
    }
}
/// The name one would get by leaving it empty, shown as a hint on the sign-in screen. With
/// simultaneous joins the actual number may be higher.
pub async fn next_guest(
    State(app): State<AppState>,
    auth: Auth,
    headers: HeaderMap,
    Q(q): Q<GuestQuery>,
) -> ApiResult<Json<Value>> {
    admit(&app, &auth, &headers, q.room.as_deref()).await?;
    let locale = spoken(&headers).unwrap_or_else(|| app.settings().locale.clone());
    Ok(Json(json!({ "name": app.db.read(move |c| profiles::guest_name(c, &locale)).await? })))
}
pub async fn guest(
    State(app): State<AppState>,
    auth: Auth,
    headers: HeaderMap,
    Body(b): Body<GuestBody>,
) -> ApiResult<Response> {
    let s = app.settings();
    let known = admit(&app, &auth, &headers, b.room.as_deref()).await?;
    let device = device_of(&headers);
    let name = b
        .name
        .filter(|n| !clean_text(n, 24).is_empty())
        .map(|n| profiles::name_ok(&n))
        .transpose()?;
    // Attempts are counted only when the room code is correct, so people who do not know it cannot
    // use up everyone's quota. More lenient for shared addresses, and devices that joined before
    // are counted separately.
    match (&known, auth.peer.shared) {
        _ if auth.peer.local => {}
        (Some(d), true) => app.limiter.check(&format!("guest:device:{d}"), 30, 600.0)?,
        (None, true) => app.limiter.check(&format!("guest:{}", auth.peer.key()), 120, 600.0)?,
        _ => app.limiter.check(&format!("guest:{}", auth.peer.key()), 30, 600.0)?,
    }
    let raw = device.unwrap_or_else(|| crate::util::hex(&crate::util::random_bytes::<32>()));
    let visitor = sha256_hex(raw.as_bytes());
    let locale = spoken(&headers).unwrap_or_else(|| s.locale.clone());
    let (token, me) = app
        .db
        .write(move |c| {
            // Taking the number and creating the profile are in the same transaction, so people
            // joining at the same time do not get the same number.
            let name = match name {
                Some(n) => n,
                None => profiles::guest_name(c, &locale)?,
            };
            let p = profiles::create(c, &name, Role::Guest, None)?;
            profiles::first_prefs(c, &p.id, &s.party.singer_defaults)?;
            profiles::remember_visitor(c, &visitor)?;
            Ok((profiles::issue_token(c, &p)?, profiles::me(c, &p.id, &s.ui)?))
        })
        .await?;
    let mut r = respond(&app, &auth, token, me, StatusCode::CREATED, true);
    add_device(&app, &auth, &mut r, &raw);
    Ok(r)
}
/// Who can add guests for others on the host: the owner, screens on the host that are not signed
/// in, and members who can adjust other people's songs.
fn can_add_guests(app: &App, auth: &Auth) -> ApiResult<()> {
    let s = app.settings();
    if !s.features.guests {
        return Err(AppError::disabled("guests"));
    }
    if (auth.profile.is_none() && auth.peer.local) || auth.role() == Some(Role::Owner) {
        return Ok(());
    }
    auth.member()?;
    if s.party.can_control == PartyLevel::Owner {
        Err(AppError::forbidden("only the owner can add guests"))
    } else {
        Ok(())
    }
}
pub async fn local_guests(
    State(app): State<AppState>,
    auth: Auth,
) -> ApiResult<Json<Vec<Profile>>> {
    can_add_guests(&app, &auth)?;
    Ok(Json(app.db.read(profiles::local_guests).await?))
}
#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LocalGuest {
    name: Option<String>,
}
impl LocalGuest {
    fn name(self) -> ApiResult<Option<String>> {
        self.name
            .filter(|n| !clean_text(n, 24).is_empty())
            .map(|n| profiles::name_ok(&n))
            .transpose()
    }
}
/// Only creates the guest; issues no credential and does not affect the operator's own sign-in.
pub async fn add_local_guest(
    State(app): State<AppState>,
    auth: Auth,
    headers: HeaderMap,
    Body(b): Body<LocalGuest>,
) -> ApiResult<(StatusCode, Json<Profile>)> {
    can_add_guests(&app, &auth)?;
    let name = b.name()?;
    if !auth.peer.local {
        app.limiter.check(&format!("guest:{}", auth.key()), 30, 600.0)?;
    }
    let s = app.settings();
    let locale = spoken(&headers).unwrap_or_else(|| s.locale.clone());
    Ok((
        StatusCode::CREATED,
        Json(
            app.db
                .write(move |c| {
                    profiles::add_local_guest(c, name, &locale, &s.party.singer_defaults)
                })
                .await?,
        ),
    ))
}
/// Only guests added on the host can be renamed. People who joined with their own device rename
/// themselves.
pub async fn rename_local_guest(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Body(b): Body<LocalGuest>,
) -> ApiResult<Json<Profile>> {
    can_add_guests(&app, &auth)?;
    let name = b.name()?.ok_or_else(|| AppError::invalid("name must be 1-24 characters"))?;
    let p = app
        .db
        .write(move |c| {
            if c.execute(
                "UPDATE profiles SET name=?2 WHERE id=?1 AND role='guest' AND local_guest=1",
                params![id, name],
            )? == 0
            {
                return Err(AppError::not_found("guest"));
            }
            profiles::need(c, &id)
        })
        .await?;
    app.profile_changed(&p);
    Ok(Json(p))
}
pub async fn logout(State(app): State<AppState>, auth: Auth) -> ApiResult<Response> {
    if let Some(h) = auth.token_hash.clone() {
        // Delete first, then notify: the other way round would miss a connection made in between.
        let gone = h.clone();
        app.db
            .write(move |c| Ok(c.execute("DELETE FROM sessions WHERE token_hash=?1", [gone])?))
            .await?;
        let _ = app.revoked.send(h);
    }
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie("", 0, proxied(&app, &auth)))])
        .into_response())
}

pub async fn me(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Me>> {
    let id = auth.login()?.id.clone();
    app.save_voices().await;
    let ui = app.settings().ui.clone();
    let me = app.db.read(move |c| profiles::me(c, &id, &ui)).await?;
    Ok(Json(shown(&app, me)))
}
/// `{profile?:{name,bio,title,card}, singer?, ui?, pin?, failed_logins_seen?}`, the first three
/// being merge patches. A null pin removes it.
pub async fn patch_me(
    State(app): State<AppState>,
    auth: Auth,
    headers: HeaderMap,
    Body(b): Body<Value>,
) -> ApiResult<Json<Me>> {
    let me = auth.person()?.clone();
    let o = b.as_object().ok_or_else(|| AppError::invalid("expected a JSON object"))?;
    if let Some(k) = o
        .keys()
        .find(|k| !["profile", "singer", "ui", "pin", "failed_logins_seen"].contains(&k.as_str()))
    {
        return Err(AppError::invalid(format!("unknown field {k}")));
    }
    let pin = match o.get("pin") {
        None => None,
        Some(_) if me.role == Role::Guest && !me.pending => {
            return Err(AppError::forbidden("guests have no PIN"));
        }
        Some(Value::Null) => Some(None),
        Some(Value::String(s)) => Some(hash(Some(s.clone())).await?),
        Some(_) => return Err(AppError::invalid("pin must be a string or null")),
    };
    if me.role == Role::Owner && app.reachable(&app.settings().network) {
        match &pin {
            Some(None) => {
                return Err(AppError::invalid(
                    "the owner needs a PIN while other devices can connect",
                ));
            }
            Some(Some(p)) if !p.long => return Err(profiles::too_short()),
            _ => {}
        }
    }
    let seen = o.get("failed_logins_seen") == Some(&Value::Bool(true));
    let singer = o.contains_key("singer");
    let device = device_of(&headers).map(|d| sha256_hex(d.as_bytes()));
    app.save_voices().await;
    let (def, keep) = (app.settings().ui.clone(), auth.token_hash.clone());
    let (out, dropped, stop) = app
        .db
        .write(move |c| {
            let old = profiles::me(c, &me.id, &def)?;
            if let Some(p) = b.get("profile") {
                const ALLOWED: [&str; 4] = ["name", "bio", "title", "card"];
                if let Some(k) =
                    p.as_object().and_then(|o| o.keys().find(|k| !ALLOWED.contains(&k.as_str())))
                {
                    return Err(AppError::invalid(format!("profile.{k} cannot be changed here")));
                }
                let mut n = settings::patch(&old.profile, p, &[])?;
                n.name = profiles::name_ok(&n.name)?;
                n.bio = clean_text(&n.bio, 300);
                if n.name != old.profile.name
                    && n.role != Role::Guest
                    && profiles::name_taken(c, &n.name, &n.id)?
                {
                    return Err(AppError::conflict("name already in use"));
                }
                for id in n.title.iter().chain(&n.card.badges) {
                    if !badge::has(c, &n.id, id)? {
                        return Err(AppError::invalid(format!("badge {id} is not earned yet")));
                    }
                }
                if n.card.badges.len() > 3 || !is_color(&n.card.color) || n.card.pattern.len() > 40
                {
                    return Err(AppError::invalid("bad card"));
                }
                if let Some(s) = &n.card.favorite_song {
                    library::need(c, s)?;
                }
                c.execute(
                    "UPDATE profiles SET name=?2,bio=?3,title=?4,card=?5 WHERE id=?1",
                    params![n.id, n.name, n.bio, n.title, serde_json::to_string(&n.card)?],
                )?;
            }
            if let Some(p) = b.get("singer") {
                let mut n = settings::patch(&old.singer, p, &[])?;
                n.fx = n.fx.map(VoiceFx::clamped);
                if !(0.0..=1.5).contains(&n.guide_level) {
                    return Err(AppError::invalid("guide_level must be 0..1.5"));
                }
                c.execute(
                    "UPDATE profiles SET singer=?2 WHERE id=?1",
                    params![old.profile.id, serde_json::to_string(&n)?],
                )?;
            }
            match b.get("ui") {
                // null: return to the server default
                Some(Value::Null) => {
                    c.execute("UPDATE profiles SET ui=NULL WHERE id=?1", [&old.profile.id])?;
                }
                Some(p) => {
                    let n = settings::patch(&old.ui, p, &[])?;
                    settings::validate_ui(&n)?;
                    c.execute(
                        "UPDATE profiles SET ui=?2 WHERE id=?1",
                        params![old.profile.id, serde_json::to_string(&n)?],
                    )?;
                }
                None => {}
            }
            let mut dropped: Vec<String> = vec![];
            if let Some(h) = pin {
                // After the PIN changes, other devices have to sign in again and API credentials
                // have to be recreated.
                dropped = profiles::set_pin(c, &old.profile.id, h, keep.as_deref())?;
                if let Some(d) = &device {
                    profiles::remember_device(c, &old.profile.id, d)?;
                }
            }
            if seen {
                c.execute(
                    "UPDATE profiles SET failed_count=0,failed_at=NULL WHERE id=?1",
                    [&old.profile.id],
                )?;
            }
            let me = profiles::me(c, &old.profile.id, &def)?;
            let stop = old.singer.save_recordings && !me.singer.save_recordings;
            Ok((me, dropped, stop))
        })
        .await?;
    for h in dropped {
        let _ = app.revoked.send(h);
    }
    app.profile_changed(&out.profile);
    if stop {
        for r in app.rooms.all() {
            app.with_room(&r, |r, _, _| r.stop_recording(&out.profile.id));
        }
    }
    // A person who is singing hears the new effects immediately.
    if singer {
        app.voices.set(&out.profile.id, out.singer.fx.clone());
        for r in app.rooms.all() {
            app.with_room(&r, |_, _, _| {});
        }
    }
    Ok(Json(shown(&app, out)))
}

async fn set_image(
    app: &std::sync::Arc<App>,
    id: &str,
    column: &'static str,
    url: Option<String>,
) -> ApiResult<Profile> {
    let id = id.to_string();
    let p = app
        .db
        .write(move |c| {
            c.execute(&format!("UPDATE profiles SET {column}=?2 WHERE id=?1"), params![id, url])?;
            profiles::need(c, &id)
        })
        .await?;
    app.profile_changed(&p);
    Ok(p)
}
fn image_path(app: &App, id: &str, kind: &str) -> ApiResult<std::path::PathBuf> {
    if !crate::util::is_id(id) {
        return Err(AppError::not_found("profile"));
    }
    Ok(app.cfg.data_dir.join("avatars").join(format!("{id}-{kind}.jpg")))
}
async fn store_image(
    app: &std::sync::Arc<App>,
    id: &str,
    kind: &'static str,
    bytes: Vec<u8>,
) -> ApiResult<Profile> {
    let (w, h) = if kind == "avatar" { (512, 512) } else { (1500, 500) };
    let path = image_path(app, id, kind)?;
    let jpg = images::process(bytes, w, h).await?;
    tokio::task::spawn_blocking(move || crate::util::write_atomic(&path, &jpg))
        .await
        .map_err(AppError::internal)??;
    set_image(app, id, kind, Some(format!("/api/v1/profiles/{id}/{kind}?v={}", now_ms() as u64)))
        .await
}
async fn upload_image(
    app: AppState,
    auth: Auth,
    kind: &'static str,
    body: Bytes,
) -> ApiResult<Json<Profile>> {
    let me = auth.login()?;
    app.limiter.check(&format!("image:{}", me.id), 20, 600.0)?;
    Ok(Json(store_image(&app, &me.id, kind, body.to_vec()).await?))
}
async fn drop_image(app: AppState, auth: Auth, kind: &'static str) -> ApiResult<Json<Profile>> {
    let id = &auth.login()?.id;
    let _ = tokio::fs::remove_file(image_path(&app, id, kind)?).await;
    Ok(Json(set_image(&app, id, kind, None).await?))
}
pub async fn put_avatar(
    State(app): State<AppState>,
    auth: Auth,
    body: Bytes,
) -> ApiResult<Json<Profile>> {
    upload_image(app, auth, "avatar", body).await
}
pub async fn put_banner(
    State(app): State<AppState>,
    auth: Auth,
    body: Bytes,
) -> ApiResult<Json<Profile>> {
    upload_image(app, auth, "banner", body).await
}
pub async fn delete_avatar(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Profile>> {
    drop_image(app, auth, "avatar").await
}
pub async fn delete_banner(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Profile>> {
    drop_image(app, auth, "banner").await
}
async fn image(
    app: AppState,
    id: String,
    kind: &str,
    method: Method,
    h: HeaderMap,
) -> ApiResult<Response> {
    files::serve(&image_path(&app, &id, kind)?, &method, &h, "image/jpeg", "private, max-age=86400")
        .await
}
/// The profile picker shows avatars, so no sign-in is needed.
pub async fn avatar(
    State(app): State<AppState>,
    Path(id): Path<String>,
    m: Method,
    h: HeaderMap,
) -> ApiResult<Response> {
    image(app, id, "avatar", m, h).await
}
pub async fn banner(
    State(app): State<AppState>,
    Path(id): Path<String>,
    m: Method,
    h: HeaderMap,
) -> ApiResult<Response> {
    image(app, id, "banner", m, h).await
}

async fn favorite(app: AppState, auth: Auth, song: String, on: bool) -> ApiResult<StatusCode> {
    let me = auth.login()?.id.clone();
    app.db.write(move |c| {
        if on { library::need(c, &song)?; c.execute("INSERT OR IGNORE INTO favorites(profile_id,song_id,created_at) VALUES(?1,?2,?3)", params![me, song, now_ms()])?; }
        else { c.execute("DELETE FROM favorites WHERE profile_id=?1 AND song_id=?2", params![me, song])?; }
        Ok(())
    }).await?;
    Ok(StatusCode::NO_CONTENT)
}
pub async fn add_favorite(
    State(app): State<AppState>,
    auth: Auth,
    Path(s): Path<String>,
) -> ApiResult<StatusCode> {
    favorite(app, auth, s, true).await
}
pub async fn remove_favorite(
    State(app): State<AppState>,
    auth: Auth,
    Path(s): Path<String>,
) -> ApiResult<StatusCode> {
    favorite(app, auth, s, false).await
}

pub async fn public_scores(app: &App, id: String) -> ApiResult<bool> {
    let ui = app.settings().ui.clone();
    app.db.read(move |c| Ok(profiles::me(c, &id, &ui)?.singer.public_scores)).await
}
async fn visible(app: &App, auth: &Auth, id: &str) -> ApiResult<()> {
    auth.reader()?;
    if auth.id() == Some(id)
        || auth.role() == Some(Role::Owner)
        || public_scores(app, id.into()).await?
    {
        Ok(())
    } else {
        Err(AppError::forbidden("scores are private"))
    }
}
pub async fn get(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<Profile>> {
    auth.reader()?;
    Ok(Json(app.db.read(move |c| profiles::need(c, &id)).await?))
}
pub async fn stats(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<ProfileStats>> {
    visible(&app, &auth, &id).await?;
    Ok(Json(app.db.read(move |c| performances::stats(c, &id)).await?))
}
pub async fn badges(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<Badge>>> {
    visible(&app, &auth, &id).await?;
    Ok(Json(app.db.read(move |c| badge::list(c, &id)).await?))
}
#[derive(serde::Deserialize)]
pub struct Paging {
    limit: Option<u32>,
    cursor: Option<String>,
}
pub async fn history(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Q(q): Q<Paging>,
) -> ApiResult<Json<Page<Performance>>> {
    visible(&app, &auth, &id).await?;
    let (limit, offset) = paging(q.limit, &q.cursor)?;
    Ok(Json(app.db.read(move |c| performances::of_profile(c, &id, limit, offset)).await?))
}

#[derive(serde::Deserialize)]
pub struct AdminPatch {
    name: Option<String>,
    role: Option<Role>,
    #[serde(default)]
    reset_pin: bool,
    /** Sets a PIN for a member. */
    pin: Option<String>,
    #[serde(default)]
    approve: bool,
    /** Unchanged when the field is absent; null returns to the general rule. */
    #[serde(default, deserialize_with = "given")]
    queue_limit: Option<Option<u32>>,
}
fn given<'d, D: serde::Deserializer<'d>>(d: D) -> Result<Option<Option<u32>>, D::Error> {
    serde::Deserialize::deserialize(d).map(Some)
}
/// The owner manages members: approving new accounts, renaming, changing roles, setting or clearing
/// the PIN.
pub async fn admin_patch(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    Body(b): Body<AdminPatch>,
) -> ApiResult<Json<Profile>> {
    let me = auth.owner()?.id.clone();
    if b.role == Some(Role::Guest) || (id == me && b.role.is_some_and(|r| r != Role::Owner)) {
        return Err(AppError::invalid("role is not allowed"));
    }
    if b.queue_limit.flatten().is_some_and(|n| n > 99) {
        return Err(AppError::invalid("queue_limit must be 0-99"));
    }
    let name = b.name.as_deref().map(profiles::name_ok).transpose()?;
    // An empty string must not be treated as "unchanged": the sender would think it had been set.
    if b.pin.as_ref().is_some_and(|p| p.is_empty() || b.reset_pin) {
        return Err(AppError::invalid("set a PIN or clear it"));
    }
    let new_pin = hash(b.pin).await?;
    let unlock = new_pin.is_some();
    let reachable = app.reachable(&app.settings().network);
    let (mut p, dropped, limits) = app
        .db
        .write(move |c| {
            let p = profiles::need(c, &id)?;
            if p.role == Role::Guest && !p.pending {
                return Err(AppError::invalid("guests must create an account themselves"));
            }
            if b.role == Some(Role::Owner) && (!p.has_pin || b.reset_pin || new_pin.is_some()) {
                return Err(AppError::invalid("an owner needs a PIN of their own"));
            }
            if b.role == Some(Role::Owner) && reachable && !profiles::pin_long(c, &id)? {
                return Err(profiles::too_short());
            }
            if b.approve || b.role.is_some() {
                profiles::set_pending(c, &id, false)?;
            }
            if (b.reset_pin || new_pin.is_some()) && p.role == Role::Owner {
                return Err(AppError::invalid("change an owner PIN from /me"));
            }
            if let Some(n) = &name {
                if profiles::name_taken(c, n, &id)? {
                    return Err(AppError::conflict("name already in use"));
                }
                c.execute("UPDATE profiles SET name=?2 WHERE id=?1", [&id, n])?;
            }
            if let Some(r) = &b.role {
                c.execute(
                    "UPDATE profiles SET role=?2 WHERE id=?1",
                    [&id, &crate::db::enum_str(r)],
                )?;
            }
            if let Some(n) = b.queue_limit {
                c.execute(
                    "UPDATE profiles SET queue_limit=?2 WHERE id=?1",
                    rusqlite::params![id, n],
                )?;
            }
            let dropped = if b.reset_pin || new_pin.is_some() {
                profiles::set_pin(c, &id, new_pin, None)?
            } else {
                vec![]
            };
            Ok((profiles::need(c, &id)?, dropped, profiles::queue_limits(c)?))
        })
        .await?;
    for h in dropped {
        let _ = app.revoked.send(h);
    }
    if unlock {
        app.limiter.forgive(&p.id);
    }
    app.voices.set_limits(limits);
    app.profile_changed(&p);
    p.queue_limit = app.voices.limit(&p.id);
    Ok(Json(p))
}
/// Deletes an account. Scores stay on the songs but no longer carry the name. The account itself or
/// the owner can delete it.
pub async fn admin_delete(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let me = auth.login()?;
    if me.role != Role::Owner && me.id != id {
        return Err(AppError::forbidden("not your profile"));
    }
    let pid = id.clone();
    let dropped = app
        .db
        .write(move |c| {
            let p = profiles::need(c, &pid)?;
            let owners: u32 =
                c.query_row("SELECT COUNT(*) FROM profiles WHERE role='owner'", [], |r| r.get(0))?;
            if p.role == Role::Owner && owners < 2 {
                return Err(AppError::conflict("the last owner cannot be deleted"));
            }
            let d = profiles::credentials(c, &pid)?;
            c.execute("DELETE FROM playlists WHERE owner=?1 AND shared=0", [&pid])?;
            c.execute("DELETE FROM profiles WHERE id=?1", [&pid])?;
            Ok(d)
        })
        .await?;
    for h in dropped {
        let _ = app.revoked.send(h);
    }
    for k in ["avatar", "banner"] {
        let _ = tokio::fs::remove_file(image_path(&app, &id, k)?).await;
    }
    Ok(StatusCode::NO_CONTENT)
}
