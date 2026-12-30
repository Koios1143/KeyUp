use super::{Body, Q, accounts};
use crate::{
    error::{ApiResult, AppError},
    model_folder::{FolderCheck, FolderInfo},
    profiles,
    security::Auth,
    services::{CalibrateRequest, Calibration, TierInfo},
    settings,
    state::{App, AppState},
    tls,
};
use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use kara_core::*;
use serde_json::{Value, json};

pub fn server_info(app: &App) -> ServerInfo {
    let s = app.settings();
    let (urls, secure_urls) = app.net.urls(&s.network);
    ServerInfo {
        outside: false,
        name: PRODUCT_NAME.into(),
        host_name: s.party.host_name.clone(),
        version: env!("CARGO_PKG_VERSION").into(),
        setup_done: s.setup_done,
        features: s.features.clone(),
        urls,
        secure_urls,
        own_url: s
            .network
            .public_url
            .as_ref()
            .and_then(|u| url::Url::parse(u).ok())
            .map(|u| u.origin().ascii_serialization()),
        link: app.tunnel.url(),
        native_audio: app.native_active(),
        scenario: None,
        start: None,
        ice_servers: s
            .network
            .ice_servers
            .iter()
            .filter(|x| x.credential.is_none())
            .cloned()
            .collect(),
    }
}
pub async fn info(State(app): State<AppState>, auth: Auth) -> Json<ServerInfo> {
    let mut i = ServerInfo { outside: auth.peer.outside(), ..server_info(&app) };
    // Someone who guessed the invitation link does not need to know the addresses at home.
    if auth.peer.tunnel && auth.profile.is_none() {
        (i.urls, i.secure_urls, i.own_url) = (vec![], vec![], None);
    }
    if auth.owner().is_ok() {
        let s = app.settings();
        (i.scenario, i.start) = (Some(s.scenario), Some(s.start));
    }
    Json(i)
}

#[derive(serde::Serialize)]
pub struct SetupStatus {
    setup_done: bool,
    /** This device can set up directly, without a setup code. */
    allowed: bool,
    /** Visible only on the host, to be shown on screen. */
    code: Option<String>,
    scenario: Scenario,
    library_path: Option<String>,
}
pub async fn setup_status(State(app): State<AppState>, auth: Auth) -> Json<SetupStatus> {
    let s = app.settings();
    let local = auth.peer.local && !s.setup_done;
    Json(SetupStatus {
        setup_done: s.setup_done,
        allowed: local,
        code: app.setup_code().filter(|_| local),
        scenario: s.scenario,
        library_path: local.then(|| s.library_path.clone()),
    })
}
#[derive(serde::Deserialize)]
pub struct Owner {
    name: String,
    pin: Option<String>,
}
#[derive(serde::Deserialize)]
pub struct Setup {
    scenario: Scenario,
    owner: Owner,
    library_path: Option<String>,
    #[serde(default)]
    tier: ModelTier,
    overrides: Option<std::collections::BTreeMap<String, String>>,
    split_backing: Option<bool>,
    languages: Option<Vec<Lang>>,
    setup_code: Option<String>,
}
#[derive(serde::Serialize)]
struct SetupDone {
    token: String,
    settings: AppSettings,
}
pub async fn setup(
    State(app): State<AppState>,
    auth: Auth,
    Body(b): Body<Setup>,
) -> ApiResult<Response> {
    let _guard = app.settings_lock.lock().await;
    auth.setup(&app, b.setup_code.as_deref())?;
    let name = profiles::name_ok(&b.owner.name)?;
    let path = b
        .library_path
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| settings::default_library(&app.cfg));
    settings::check_library(&path)?;
    app.save_mics();
    let mut s = AppSettings::for_scenario(b.scenario, path);
    let old = app.settings();
    // Keep the microphones and network port already chosen during setup.
    s.audio.mics = old.audio.mics.clone();
    (s.network.port, s.network.https_port) = (old.network.port, old.network.https_port);
    s.models.tier = b.tier;
    if let Some(l) = b.languages {
        s.models.languages = settings::languages(l)?;
    }
    if let Some(o) = b.overrides {
        s.models.overrides = o;
    }
    if let Some(v) = b.split_backing {
        s.models.split_backing = v;
    }
    if s.models.tier != ModelTier::Auto {
        app.services.models.check(&s.models).await?;
    }
    s.setup_done = true;
    if !auth.peer.local && b.owner.pin.as_deref().is_none_or(str::is_empty) {
        return Err(AppError::invalid("a PIN is required when setting up from another device"));
    }
    // If other devices will be able to connect once setup is complete, it has to be long enough
    // now.
    if b.owner.pin.as_deref().is_some_and(|p| !p.is_empty() && !profiles::is_long(p))
        && (!auth.peer.local || app.reachable(&s.network))
    {
        return Err(profiles::too_short());
    }
    let pin = match b.owner.pin.filter(|p| !p.is_empty()) {
        Some(p) => Some(
            tokio::task::spawn_blocking(move || profiles::hash_pin(&p))
                .await
                .map_err(AppError::internal)??,
        ),
        None => None,
    };
    app.apply_settings(s).await?;
    let (ui, first) = (app.settings().ui.clone(), app.settings().party.singer_defaults.clone());
    let made = app
        .db
        .write(move |c| {
            // An interrupted earlier setup may have left an unused owner.
            c.execute("DELETE FROM profiles WHERE role='owner'", [])?;
            let p = profiles::create(c, &name, Role::Owner, pin)?;
            profiles::first_prefs(c, &p.id, &first)?;
            Ok((profiles::issue_token(c, &p)?, profiles::me(c, &p.id, &ui)?))
        })
        .await;
    let (token, me) = match made {
        Ok(x) => x,
        Err(e) => {
            let mut back = (*app.settings()).clone();
            back.setup_done = false;
            let _ = app.apply_settings(back).await;
            return Err(e);
        }
    };
    let cookie = accounts::respond(&app, &auth, token.clone(), me, StatusCode::OK, true)
        .headers()
        .get(header::SET_COOKIE)
        .cloned();
    let mut r =
        Json(SetupDone { token, settings: settings::public(&app.settings()) }).into_response();
    if let Some(c) = cookie {
        r.headers_mut().append(header::SET_COOKIE, c);
    }
    Ok(r)
}

pub async fn hardware(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<HardwareInfo>> {
    auth.owner_or_setup(&app)?;
    Ok(Json(app.services.models.hardware().await?))
}
pub async fn settings(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<AppSettings>> {
    auth.owner_or_setup(&app)?;
    if let Ok(_g) = app.settings_lock.try_lock() {
        app.save_mics();
    }
    Ok(Json(settings::public(&app.settings())))
}
pub async fn patch_settings(
    State(app): State<AppState>,
    auth: Auth,
    Body(mut p): Body<Value>,
) -> ApiResult<Json<AppSettings>> {
    auth.owner_or_setup(&app)?;
    settings::upgrade(&mut p);
    if let Some(k) = ["setup_done", "scenes"].iter().find(|k| p.get(**k).is_some()) {
        return Err(AppError::invalid(format!("{k} cannot be changed")));
    }
    let _guard = app.settings_lock.lock().await;
    app.save_mics();
    let old = app.settings();
    let mut new: AppSettings = settings::patch(&*old, &p, &["models.overrides", "library_host"])?;
    settings::keep_pairing(&old, &mut new)?;
    settings::validate(&mut new)?;
    // Check only when changed, so a host with swapped hardware can still change other settings.
    let picks =
        |s: &AppSettings| (s.models.tier, s.models.overrides.clone(), s.models.split_backing);
    if picks(&new) != picks(&old) {
        app.services.models.check(&new.models).await?;
    }
    let r = change(&app, &auth, &old, new).await?;
    Ok(Json(r))
}
/// Applies and saves new settings. When this would let others connect to this machine, the owner's
/// PIN must be long enough.
async fn change(
    app: &AppState,
    auth: &Auth,
    old: &AppSettings,
    new: AppSettings,
) -> ApiResult<AppSettings> {
    if new.network.lan && !old.network.lan && auth.profile.as_ref().is_some_and(|o| !o.has_pin) {
        return Err(AppError::invalid("set an owner PIN before turning on LAN access"));
    }
    if app.reachable(&new.network)
        && !app.reachable(&old.network)
        && app.db.read(profiles::short_owner_pin).await?
    {
        return Err(profiles::too_short());
    }
    app.apply_settings(new).await?;
    Ok(settings::public(&app.settings()))
}
pub async fn scenes(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Scenes>> {
    auth.owner()?;
    let s = app.settings();
    Ok(Json(Scenes {
        current: s.scenario,
        scenes: Scenario::ALL
            .map(|id| {
                let (x, preset) = (s.scene(id, false), s.scene(id, true));
                Scene {
                    id,
                    used: id == s.scenario || s.scenes.contains_key(&id),
                    native: app.native_for(id, x.engine),
                    settings: x,
                    preset_native: app.native_for(id, preset.engine),
                    preset,
                }
            })
            .into(),
    }))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Switch {
    scenario: Scenario,
    /** Items to change along with the switch. */
    #[serde(default)]
    adjust: Option<Value>,
    /** Return to the defaults instead of using the last ones. */
    #[serde(default)]
    reset: bool,
}
/// Changes everything at once and saves only once, so an interruption cannot leave it half changed.
pub async fn switch_scene(
    State(app): State<AppState>,
    auth: Auth,
    Body(b): Body<Switch>,
) -> ApiResult<Json<AppSettings>> {
    auth.owner()?;
    let _guard = app.settings_lock.lock().await;
    app.save_mics();
    let old = app.settings();
    let mut to = old.scene(b.scenario, b.reset);
    if let Some(p) = b.adjust {
        to = settings::patch(&to, &p, &[])?;
    }
    let mut new = (*old).clone();
    new.switch(b.scenario, &to);
    settings::validate(&mut new)?;
    Ok(Json(change(&app, &auth, &old, new).await?))
}

pub async fn models(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Vec<ModelInfo>>> {
    if app.settings().setup_done {
        auth.member()?;
    } else {
        auth.setup(&app, None)?;
    }
    Ok(Json(app.services.models.list().await?))
}
pub async fn download_model(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<(StatusCode, Json<ModelInfo>)> {
    auth.owner_or_setup(&app)?;
    Ok((StatusCode::ACCEPTED, Json(app.services.models.download(&id).await?)))
}
pub async fn cancel_model(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    auth.owner_or_setup(&app)?;
    app.services.models.cancel_download(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}
/// The models each tier uses.
pub async fn tiers(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<Vec<TierInfo>>> {
    if app.settings().setup_done {
        auth.member()?;
    } else {
        auth.setup(&app, None)?;
    }
    Ok(Json(app.services.models.tiers().await?))
}
/// The processing options this machine can choose; unavailable ones come with the reason.
pub async fn model_options(
    State(app): State<AppState>,
    auth: Auth,
) -> ApiResult<Json<ModelOptions>> {
    if app.settings().setup_done {
        auth.member()?;
    } else {
        auth.setup(&app, None)?;
    }
    Ok(Json(app.services.models.options().await?))
}
/// The list shown to the user before downloading.
pub async fn plan_models(
    State(app): State<AppState>,
    auth: Auth,
    Body(mut p): Body<PlanRequest>,
) -> ApiResult<Json<DownloadPlan>> {
    if app.settings().setup_done {
        auth.member()?;
    } else {
        auth.setup(&app, None)?;
    }
    p.languages = p.languages.map(settings::languages).transpose()?;
    fill(&app, &mut p);
    Ok(Json(app.services.models.plan(p).await?))
}
/// Fields not given use the current settings.
fn fill(app: &App, p: &mut PlanRequest) {
    let m = app.settings().models.clone();
    p.tier.get_or_insert(m.tier);
    p.languages.get_or_insert(m.languages);
    p.overrides.get_or_insert(m.overrides);
    p.split_backing.get_or_insert(m.split_backing);
    p.read_titles.get_or_insert(m.read_titles);
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Install {
    ids: Vec<String>,
}
pub async fn install_models(
    State(app): State<AppState>,
    auth: Auth,
    Body(b): Body<Install>,
) -> ApiResult<(StatusCode, Json<DownloadPlan>)> {
    auth.owner_or_setup(&app)?;
    if b.ids.is_empty() || b.ids.len() > 100 {
        return Err(AppError::invalid("choose 1-100 items"));
    }
    app.services.models.install(b.ids).await?;
    current_plan(&app).await
}
async fn current_plan(app: &AppState) -> ApiResult<(StatusCode, Json<DownloadPlan>)> {
    let mut p = PlanRequest::default();
    fill(app, &mut p);
    Ok((StatusCode::ACCEPTED, Json(app.services.models.plan(p).await?)))
}
/// Reinstalls the Python environment. Progress is the same as for model downloads, under
/// `python-env` in the list.
pub async fn repair_python(
    State(app): State<AppState>,
    auth: Auth,
) -> ApiResult<(StatusCode, Json<DownloadPlan>)> {
    auth.owner()?;
    // Songs handed to a compute host do not use this machine's Python.
    if app
        .services
        .imports
        .jobs()
        .await
        .iter()
        .any(|j| matches!(j.state, JobState::Running | JobState::WaitingForGpu) && j.host.is_none())
    {
        return Err(AppError::conflict("wait until the songs being processed are done"));
    }
    app.services.models.repair_python().await?;
    current_plan(&app).await
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Folder {
    /** Absent for the standard folder. */
    #[serde(default)]
    path: Option<String>,
}
pub async fn model_folder(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<FolderInfo>> {
    auth.owner_or_setup(&app)?;
    Ok(Json(app.services.models.folder().await?))
}
pub async fn check_model_folder(
    State(app): State<AppState>,
    auth: Auth,
    Body(b): Body<Folder>,
) -> ApiResult<Json<FolderCheck>> {
    auth.owner_or_setup(&app)?;
    Ok(Json(app.services.models.check_folder(b.path).await?))
}
pub async fn move_models(
    State(app): State<AppState>,
    auth: Auth,
    Body(b): Body<Folder>,
) -> ApiResult<(StatusCode, Json<FolderInfo>)> {
    auth.owner_or_setup(&app)?;
    app.services.models.move_folder(b.path).await?;
    Ok((StatusCode::ACCEPTED, Json(app.services.models.folder().await?)))
}
pub async fn cancel_move(State(app): State<AppState>, auth: Auth) -> ApiResult<StatusCode> {
    auth.owner_or_setup(&app)?;
    app.services.models.cancel_move().await;
    Ok(StatusCode::NO_CONTENT)
}
pub async fn remove_model(
    State(app): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    auth.owner()?;
    app.services.models.remove(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}
pub async fn audio_devices(
    State(app): State<AppState>,
    auth: Auth,
) -> ApiResult<Json<Vec<AudioDevice>>> {
    auth.owner_or_setup(&app)?;
    Ok(Json(app.services.audio.devices().await?))
}
/// Returns null when the engine is not running.
pub async fn audio_status(
    State(app): State<AppState>,
    auth: Auth,
) -> ApiResult<Json<Option<crate::services::AudioStatus>>> {
    auth.reader()?;
    Ok(Json(app.services.audio.status().filter(|_| app.native_active())))
}
pub async fn calibrate(
    State(app): State<AppState>,
    auth: Auth,
    body: Option<Json<CalibrateRequest>>,
) -> ApiResult<Json<Calibration>> {
    auth.owner_or_setup(&app)?;
    if app.rooms.local().lock().room.phase == RoomPhase::Singing {
        return Err(AppError::conflict("stop the current song first"));
    }
    let mut r = body.map(|b| b.0).unwrap_or_default();
    // Microphones already connected: those of this host, or phones in the local room.
    if let Some(id) = &r.mic_id {
        if !app.rooms.local().lock().room.mics.iter().any(|m| m.enabled && &m.id == id) {
            return Err(AppError::not_found("microphone"));
        }
        r.input_device = None;
    }
    let mut a = app.settings().audio.clone();
    // When measuring a different set of devices, only return the result without overwriting the
    // latency of the current devices.
    let current = r.output_device.as_ref().is_none_or(|d| Some(d) == a.output_device.as_ref())
        && r.input_device.as_ref().is_none_or(|d| {
            a.mics
                .iter()
                .find(|m| m.enabled)
                .is_some_and(|m| m.device_id == *d && m.channel == r.channel)
        });
    if r.output_device.is_some() {
        a.output_device = r.output_device;
    }
    // Without a specified microphone, measure the first one currently configured.
    let mic = r.mic_id.or_else(|| {
        r.input_device.map(|device_id| {
            a.mics = vec![MicConfig {
                id: "calibration".into(),
                device_id,
                channel: r.channel,
                label: String::new(),
                gain_db: 0.0,
                fx: kara_core::FxPreset::Off.fx(),
                enabled: true,
                profile_id: None,
            }];
            "calibration".to_string()
        })
    });
    let c = app.services.audio.calibrate(a, mic).await?;
    // Written into the settings only when the confidence is high enough; otherwise the user can
    // retry.
    if current && c.confidence >= 0.5 {
        let _guard = app.settings_lock.lock().await;
        app.save_mics();
        let mut s = (*app.settings()).clone();
        s.audio.round_trip_ms = Some(c.round_trip_ms);
        app.apply_settings(s).await?;
    }
    Ok(Json(c))
}

#[derive(serde::Deserialize)]
pub struct QrText {
    text: String,
}
pub async fn qr(Q(q): Q<QrText>) -> ApiResult<Response> {
    if q.text.is_empty() || q.text.len() > 1024 {
        return Err(AppError::invalid("text must be 1-1024 bytes"));
    }
    let code = qrcode::QrCode::with_error_correction_level(q.text.as_bytes(), qrcode::EcLevel::M)
        .map_err(|e| AppError::invalid(e.to_string()))?;
    let svg = code
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(256, 256)
        .quiet_zone(true)
        .build();
    Ok((
        [(header::CONTENT_TYPE, "image/svg+xml"), (header::CACHE_CONTROL, "public, max-age=86400")],
        svg,
    )
        .into_response())
}

/// HTTPS status and the steps to install the certificate.
pub async fn tls(State(app): State<AppState>, auth: Auth) -> Json<Value> {
    let n = app.settings().network.clone();
    let ca = tls::Paths::new(&app.cfg.data_dir).ca();
    let self_signed = matches!(n.https, HttpsMode::SelfSigned | HttpsMode::Fixed) && ca.exists();
    let owner = auth.role() == Some(Role::Owner) || auth.peer.local;
    let steps = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let instructions = if !self_signed {
        json!([])
    } else {
        json!([
            { "platform": "ios", "steps": steps(&["Open the download link in Safari and allow the profile", "Open Settings, then Profile Downloaded, and install it", "In Settings, General, About, Certificate Trust Settings, turn the certificate on", "Open the https address again"]) },
            { "platform": "android", "steps": steps(&["Download the certificate", "Open Settings, search for \"CA certificate\" and install it", "Choose the file you downloaded", "Open the https address again"]) },
            { "platform": "windows", "steps": steps(&["Download and open the certificate, then choose Install Certificate", "Choose Current User, then Place all certificates in the following store, then Trusted Root Certification Authorities", "Restart the browser"]) },
            { "platform": "macos", "steps": steps(&["Download and open the certificate, and add it to the login keychain", "Find it in Keychain Access and set Trust to Always Trust", "Restart the browser"]) },
            { "platform": "linux", "steps": steps(&["Download the certificate", "In the certificate settings of the browser, import it under Authorities and trust it for identifying websites"]) },
        ])
    };
    Json(json!({
        "mode": n.https, "active": app.net.address(true).is_some(), "secure_urls": if auth.peer.tunnel && auth.profile.is_none() { vec![] } else { app.net.urls(&n).1 },
        "ca_url": self_signed.then_some("/api/v1/tls/ca.crt"), "instructions": instructions,
        "error": app.net.https_error().filter(|_| owner),
        "tailscale_name": if owner { tls::tailscale_name().await } else { None },
        "connected_securely": auth.peer.secure,
    }))
}
/// Only serves the public certificate; the private key is never sent over the network.
pub async fn ca(State(app): State<AppState>) -> ApiResult<Response> {
    if !matches!(app.settings().network.https, HttpsMode::SelfSigned | HttpsMode::Fixed) {
        return Err(AppError::not_found("certificate"));
    }
    let pem = tokio::fs::read(tls::Paths::new(&app.cfg.data_dir).ca()).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/x-x509-ca-cert"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"karaoke-ca.crt\""),
        ],
        pem,
    )
        .into_response())
}
