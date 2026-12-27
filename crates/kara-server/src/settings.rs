//! Reading, writing, merging and checking the settings file.
use crate::{
    config::ServerConfig,
    error::{ApiResult, AppError},
    util::{is_color, write_atomic},
};
use kara_core::*;
use serde_json::Value;
use std::path::Path;

pub fn file(cfg: &ServerConfig) -> std::path::PathBuf {
    cfg.data_dir.join("settings.json")
}
pub fn default_library(cfg: &ServerConfig) -> String {
    cfg.data_dir.join("library").to_string_lossy().into_owned()
}

/// The last settings known to work, used when the settings file is damaged.
fn backup(cfg: &ServerConfig) -> std::path::PathBuf {
    cfg.data_dir.join("settings.json.bak")
}

pub fn load(cfg: &ServerConfig) -> anyhow::Result<AppSettings> {
    let path = file(cfg);
    let parse = |b: &[u8]| -> anyhow::Result<AppSettings> {
        let mut saved: Value = serde_json::from_slice(b)
            .map_err(|e| anyhow::anyhow!("{} is not valid JSON: {e}", path.display()))?;
        upgrade(&mut saved);
        split_import(&mut saved);
        let scenario = serde_json::from_value(saved.get("scenario").cloned().unwrap_or_default())
            .unwrap_or_default();
        // Start from the scenario defaults, so fields missing from an old settings file are filled
        // in automatically.
        let mut v =
            serde_json::to_value(AppSettings::for_scenario(scenario, default_library(cfg)))?;
        merge(&mut v, &saved);
        keep_unlimited(&mut v, &saved);
        serde_json::from_value(v)
            .map_err(|e| anyhow::anyhow!("{} has a wrong value: {e}", path.display()))
    };
    match std::fs::read(&path) {
        Ok(b) => {
            let bad = match parse(&b) {
                Ok(s) => {
                    if std::fs::read(backup(cfg)).ok().as_deref() != Some(&b[..]) {
                        let _ = write_atomic(&backup(cfg), &b);
                    }
                    return Ok(s);
                }
                Err(e) => e,
            };
            // A power cut can damage the settings file. Returning to first-time setup would let
            // anyone claim the host again, so without a backup it is better to stop.
            let Ok(old) = std::fs::read(backup(cfg)) else {
                anyhow::bail!(
                    "{bad}. Correct the file, or delete it to go through first setup again; songs and accounts are kept"
                )
            };
            let s = parse(&old).map_err(|_| bad)?;
            let kept = cfg.data_dir.join("settings.damaged.json");
            tracing::error!(
                "the settings file is damaged, using the previous settings; the damaged file is kept at {}",
                kept.display()
            );
            write_atomic(&kept, &b)?;
            write_atomic(&path, &old)?;
            Ok(s)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let scenario = cfg.scenario.unwrap_or(if cfg.headless {
                Scenario::Server
            } else {
                Scenario::Personal
            });
            Ok(AppSettings::for_scenario(scenario, default_library(cfg)))
        }
        Err(e) => Err(e.into()),
    }
}
pub fn save(cfg: &ServerConfig, s: &AppSettings) -> ApiResult<()> {
    let b = serde_json::to_vec_pretty(s)?;
    write_atomic(&file(cfg), &b)?;
    if let Err(e) = write_atomic(&backup(cfg), &b) {
        tracing::warn!("settings backup: {e}");
    }
    Ok(())
}
/// Startup check: replace unreasonable parts with defaults and log them, and let the server start
/// as usual so they can be fixed from the screen.
pub fn repair(cfg: &ServerConfig, s: &mut AppSettings) -> anyhow::Result<()> {
    // Keep the settings when the certificate files are missing; `net::apply` reports it, and HTTP
    // still works.
    let check = |s: &AppSettings| {
        let mut t = s.clone();
        if t.network.https == HttpsMode::Custom {
            t.network.https = HttpsMode::SelfSigned;
        }
        validate(&mut t).map(|_| t)
    };
    if let Err(first) = check(s) {
        let good = AppSettings::for_scenario(s.scenario, default_library(cfg));
        macro_rules! part { ($($p:ident).+) => {{
            let mut t = good.clone();
            t.$($p).+ = s.$($p).+.clone();
            if let Err(e) = check(&t) { tracing::error!("the setting {} is wrong, using the default: {}", stringify!($($p).+), e.0.message); s.$($p).+ = good.$($p).+.clone(); }
        }}; }
        part!(models.languages);
        part!(models.compute_hosts);
        part!(models.mirror);
        part!(models.parallel_jobs);
        part!(network.ice_servers);
        part!(network.public_url);
        part!(network);
        part!(audio.mics);
        part!(audio);
        part!(import.proxy);
        part!(import);
        part!(party);
        part!(backgrounds);
        part!(skin);
        part!(ui);
        if check(s).is_err() {
            anyhow::bail!("the settings file is wrong: {}", first.0.message);
        }
    }
    let https = s.network.https;
    *s = check(s).map_err(|e| anyhow::anyhow!("the settings file is wrong: {}", e.0.message))?;
    s.network.https = https;
    Ok(())
}

/// Rename old field names to the current ones, for the settings file and `PATCH /settings`.
/// `PartySettings` handles value conversion.
pub fn upgrade(v: &mut Value) {
    // The old number could only be raised and had no effect below what the models need. 6500 was
    // the default at the time, not a user's choice.
    if let Some(m) = v.get_mut("models").and_then(Value::as_object_mut) {
        if let Some(old) = m.remove("min_free_vram_mb")
            && old != 6500
        {
            m.entry("start_vram_mb").or_insert(old);
        }
        // Previously only one processing host could be paired.
        if let Some(mut old) = m.remove("compute_host") {
            if let Some(p) = old.as_object_mut().and_then(|o| o.remove("prefer")) {
                m.entry("prefer_hosts").or_insert(p);
            }
            let named = old.get("url").is_some() || old.get("token").is_some_and(|t| t != "");
            if old.is_null() || named {
                m.entry("compute_hosts").or_insert(if named {
                    Value::Array(vec![old])
                } else {
                    Value::Array(vec![])
                });
            }
        }
    }
    let Some(p) = v.get_mut("party").and_then(Value::as_object_mut) else { return };
    for k in ["skip", "import", "insert", "reorder", "control"] {
        if let Some(old) = p.remove(&format!("guests_can_{k}")) {
            p.entry(format!("can_{k}")).or_insert(old);
        }
    }
}

/// One-off requests used to be part of the import permission. Only for the settings file: changing
/// import via `PATCH /settings` must not touch one-off requests.
fn split_import(v: &mut Value) {
    let Some(p) = v.get_mut("party").and_then(Value::as_object_mut) else { return };
    if p.contains_key("can_once") {
        return;
    }
    let Some(old) = p.get("can_import").cloned() else { return };
    // "Everyone" was the default at the time, not a user's choice: everyone can still request
    // one-off songs, and keeping in the library now uses the current default.
    if old == "everyone" || old == true {
        p.remove("can_import");
    }
    p.insert("can_once".into(), old);
}

/// RFC 7396 JSON merge patch。
pub fn merge(target: &mut Value, patch: &Value) {
    let Value::Object(p) = patch else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Default::default());
    }
    let Value::Object(t) = target else { return };
    for (k, v) in p {
        if v.is_null() {
            t.remove(k);
        } else {
            merge(t.entry(k.clone()).or_insert(Value::Null), v);
        }
    }
}
/// The defaults of these two limits are not empty, so null has to be kept to mean unlimited and
/// must not revert to the default like other fields.
fn keep_unlimited(target: &mut Value, patch: &Value) {
    for k in ["max_queue", "max_list_songs"] {
        if patch["party"].get(k).is_some_and(Value::is_null) {
            target["party"][k] = Value::Null;
        }
    }
}
/// Find fields in the patch that do not exist, so a typo is not mistaken for having taken effect.
fn unknown(known: &Value, patch: &Value, path: &str) -> Option<String> {
    let (Value::Object(k), Value::Object(p)) = (known, patch) else { return None };
    p.iter().find_map(|(name, v)| {
        let at = if path.is_empty() { name.clone() } else { format!("{path}.{name}") };
        match k.get(name) {
            None => Some(at),
            Some(kv) => unknown(kv, v, &at),
        }
    })
}
/// Merge, then convert back to the type. `open` is the fields that allow arbitrary keys.
pub fn patch<T: serde::Serialize + serde::de::DeserializeOwned>(
    current: &T,
    patch: &Value,
    open: &[&str],
) -> ApiResult<T> {
    if !patch.is_object() {
        return Err(AppError::invalid("expected a JSON object"));
    }
    let mut v = serde_json::to_value(current)?;
    if let Some(k) = unknown(&v, patch, "").filter(|k| !open.iter().any(|o| k.starts_with(o))) {
        return Err(AppError::invalid(format!("unknown field {k}")));
    }
    merge(&mut v, patch);
    keep_unlimited(&mut v, patch);
    serde_json::from_value(v).map_err(|e| AppError::invalid(e.to_string()))
}

fn range(name: &str, v: f32, lo: f32, hi: f32) -> ApiResult<()> {
    if (lo..=hi).contains(&v) {
        Ok(())
    } else {
        Err(AppError::invalid(format!("{name} must be {lo}..{hi}")))
    }
}
/// The id may stay after a skin is deleted, and the screen then uses the built-in appearance, so
/// its existence is not checked.
fn validate_skin(s: &SkinChoice) -> ApiResult<()> {
    if s.id.as_deref().is_none_or(crate::util::is_id) && s.off.len() <= 20 {
        Ok(())
    } else {
        Err(AppError::invalid("skin.id must be the id of a skin"))
    }
}
pub fn validate_ui(u: &UiPrefs) -> ApiResult<()> {
    if u.theme.colors.len() != 5 || !u.theme.colors.iter().all(|c| is_color(c)) {
        return Err(AppError::invalid("theme.colors must be five #rrggbb values"));
    }
    range("theme.glass_opacity", u.theme.glass_opacity, 0.0, 1.0)?;
    range("theme.glass_blur_px", u.theme.glass_blur_px, 0.0, 120.0)?;
    range("theme.radius_px", u.theme.radius_px, 0.0, 60.0)?;
    range("pitch.height", u.pitch.height, 0.05, 1.0)?;
    range("pitch.seconds_ahead", u.pitch.seconds_ahead, 1.0, 30.0)?;
    range("lyrics.scale", u.lyrics.scale, 0.3, 4.0)?;
    range("lyrics.outline", u.lyrics.outline, 0.0, 20.0)?;
    range("lyrics.idle_opacity", u.lyrics.idle_opacity, 0.0, 1.0)?;
    range("stage.dim", u.stage.dim, 0.0, 1.0)?;
    if let Some(s) = &u.skin {
        validate_skin(s)?;
    }
    if u.stage.items.len() > 50 {
        return Err(AppError::invalid("too many stage items"));
    }
    for i in &u.stage.items {
        for v in [i.x, i.y, i.w, i.h] {
            range("stage.items", v, -1.0, 2.0)?;
        }
    }
    if [&u.theme.preset, &u.theme.font].iter().any(|s| s.len() > 100)
        || serde_json::to_string(u)?.len() > 32_000
    {
        return Err(AppError::invalid("ui preferences are too large"));
    }
    Ok(())
}
/// Only accept URLs that WebRTC can use; TURN requires a username and password.
pub fn validate_ice(list: &[IceServer]) -> ApiResult<()> {
    if list.len() > 10 {
        return Err(AppError::invalid("too many ICE servers"));
    }
    for s in list {
        let kind = |u: &str, k: [&str; 2]| {
            k.iter().any(|k| u.to_ascii_lowercase().strip_prefix(k).is_some_and(|r| !r.is_empty()))
        };
        let turn = s.urls.iter().any(|u| kind(u, ["turn:", "turns:"]));
        let ok = |u: &String| {
            u.len() <= 300
                && !u.chars().any(|c| c.is_whitespace() || c.is_control())
                && (kind(u, ["stun:", "stuns:"]) || kind(u, ["turn:", "turns:"]))
        };
        if s.urls.is_empty() || s.urls.len() > 10 || !s.urls.iter().all(ok) {
            return Err(AppError::invalid("ICE servers need stun: or turn: addresses"));
        }
        let filled =
            |v: &Option<String>| v.as_ref().is_some_and(|v| !v.is_empty() && v.len() <= 500);
        if turn && !(filled(&s.username) && filled(&s.credential)) {
            return Err(AppError::invalid("TURN servers need a username and credential"));
        }
    }
    Ok(())
}
/// Languages sung: remove duplicates, at least one.
pub fn languages(l: Vec<Lang>) -> ApiResult<Vec<Lang>> {
    let mut out: Vec<Lang> = vec![];
    if l.contains(&Lang::Unknown) {
        return Err(AppError::invalid("models.languages has an unknown language"));
    }
    for x in l {
        if !out.contains(&x) {
            out.push(x);
        }
    }
    if out.is_empty() { Err(AppError::invalid("choose at least one language")) } else { Ok(out) }
}
/// Settings that may be sent to screens: without the compute host's credentials.
pub fn public(s: &AppSettings) -> AppSettings {
    let mut s = s.clone();
    for h in &mut s.models.compute_hosts {
        h.token.clear();
    }
    if let Some(h) = &mut s.library_host {
        h.token.clear();
    }
    s
}
/// Ordinary settings can only change the other host's name and usage (`download`, `keep_gb`), or
/// disconnect. Changing hosts requires pairing again, so the credentials are never sent to another
/// address.
pub fn keep_pairing(old: &AppSettings, new: &mut AppSettings) -> ApiResult<()> {
    if let Some(n) = &mut new.library_host {
        match &old.library_host {
            Some(o) if o.url == n.url && (n.token.is_empty() || n.token == o.token) => {
                n.token = o.token.clone();
                n.since = o.since;
            }
            _ => return Err(AppError::invalid("pair with the library host first")),
        }
    }
    for n in &mut new.models.compute_hosts {
        match old.models.compute_hosts.iter().find(|o| o.url == n.url) {
            Some(o) if n.token.is_empty() || n.token == o.token => {
                (n.token, n.id) = (o.token.clone(), o.id.clone())
            }
            _ => return Err(AppError::invalid("pair with the compute host first")),
        }
    }
    Ok(())
}
/// Check the settings; microphone effects out of range are clamped.
pub fn validate(s: &mut AppSettings) -> ApiResult<()> {
    s.models.languages = languages(std::mem::take(&mut s.models.languages))?;
    let hosts = &s.models.compute_hosts;
    if hosts.len() > crate::compute::pool::MAX_HOSTS
        || hosts.iter().enumerate().any(|(i, h)| hosts[..i].iter().any(|o| o.url == h.url))
    {
        return Err(AppError::invalid(format!(
            "at most {} different compute hosts",
            crate::compute::pool::MAX_HOSTS
        )));
    }
    if s.library_host.as_ref().and_then(|h| h.keep_gb).is_some_and(|g| !(g > 0.0 && g <= 100_000.0))
    {
        return Err(AppError::invalid("library_host.keep_gb must be above 0"));
    }
    validate_ice(&s.network.ice_servers)?;
    range("backgrounds.seconds", s.backgrounds.seconds as f32, 5.0, 120.0)?;
    validate_skin(&s.skin)?;
    for m in &mut s.audio.mics {
        m.fx = m.fx.clone().clamped();
    }
    let n = &s.network;
    if n.port == 0 || n.https_port == 0 {
        return Err(AppError::invalid("port must be 1-65535"));
    }
    if n.https != HttpsMode::Off && n.port == n.https_port {
        return Err(AppError::invalid("port and https_port must differ"));
    }
    if n.https == HttpsMode::Custom {
        for (name, p) in [("cert_path", &n.cert_path), ("key_path", &n.key_path)] {
            if !p.as_deref().is_some_and(|p| Path::new(p).is_file()) {
                return Err(AppError::invalid(format!("network.{name} must be an existing file")));
            }
        }
    }
    if let Some(u) = &n.public_url {
        let ok = url::Url::parse(u).is_ok_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.host_str().is_some()
                && u.username().is_empty()
        });
        if !ok {
            return Err(AppError::invalid("network.public_url must be an http(s) URL"));
        }
    }
    let a = &s.audio;
    range("audio.master", a.master, 0.0, 1.5)?;
    range("audio.video_offset_ms", a.video_offset_ms, -2000.0, 2000.0)?;
    range("audio.screen_delay_ms", a.screen_delay_ms, 0.0, 1000.0)?;
    if let Some(r) = a.round_trip_ms {
        range("audio.round_trip_ms", r, 0.0, 2000.0)?;
    }
    if a.mics.len() > 16 {
        return Err(AppError::invalid("at most 16 microphones"));
    }
    let mut ids = std::collections::HashSet::new();
    for m in &a.mics {
        if !crate::util::is_id(&m.id) || !ids.insert(&m.id) {
            return Err(AppError::invalid("microphone ids must be unique"));
        }
        range("audio.mics.gain_db", m.gain_db, -60.0, 24.0)?;
    }
    if s.models.parallel_jobs == 0 || s.models.parallel_jobs > 8 {
        return Err(AppError::invalid("models.parallel_jobs must be 1-8"));
    }
    for (name, u) in [("models.mirror", &s.models.mirror), ("import.proxy", &s.import.proxy)] {
        if let Some(u) = u
            && url::Url::parse(u).is_err()
        {
            return Err(AppError::invalid(format!("{name} must be a URL")));
        }
    }
    if !(144..=4320).contains(&s.import.max_video_height) {
        return Err(AppError::invalid("import.max_video_height must be 144-4320"));
    }
    if s.party.start_countdown_s > 15 {
        return Err(AppError::invalid("party.start_countdown_s must be 0-15"));
    }
    range("party.singer_defaults.guide_level", s.party.singer_defaults.guide_level, 0.0, 1.5)?;
    if s.party.host_name.chars().count() > 40 {
        return Err(AppError::invalid("party.host_name must be at most 40 characters"));
    }
    s.party.host_name = crate::util::clean_text(&s.party.host_name, 40);
    if s.party.host_name.is_empty() {
        s.party.host_name = PRODUCT_NAME.into();
    }
    if s.party.show_result_ms > 600_000 {
        return Err(AppError::invalid("party.show_result_ms must be at most 600000"));
    }
    if !(5..=30).contains(&s.party.max_song_minutes) {
        return Err(AppError::invalid("party.max_song_minutes must be 5-30"));
    }
    if s.party.max_queue.is_some_and(|n| !(1..=200).contains(&n)) {
        return Err(AppError::invalid("party.max_queue must be 1-200"));
    }
    if s.party.max_list_songs.is_some_and(|n| !(1..=50).contains(&n)) {
        return Err(AppError::invalid("party.max_list_songs must be 1-50"));
    }
    if s.party.max_per_person == Some(0) {
        return Err(AppError::invalid("party.max_per_person must be at least 1"));
    }
    validate_ui(&s.ui)
}
/// The library path must be a writable absolute path; create it if it does not exist.
pub fn check_library(path: &str) -> ApiResult<()> {
    let p = Path::new(path);
    if !p.is_absolute() {
        return Err(AppError::invalid("library_path must be absolute"));
    }
    let probe =
        p.join(format!(".write-test-{}", crate::util::hex(&crate::util::random_bytes::<4>())));
    std::fs::create_dir_all(p)
        .and_then(|_| std::fs::write(&probe, b""))
        .map_err(|e| AppError::invalid(format!("library_path is not writable: {}", e.kind())))?;
    let _ = std::fs::remove_file(probe);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn s() -> AppSettings {
        AppSettings::for_scenario(Scenario::Personal, "/x".into())
    }
    #[test]
    fn patch_keeps_other_fields_and_clears_with_null() {
        let mut a = s();
        a.network.public_url = Some("https://a.example".into());
        let b = patch(&a, &json!({"network": {"public_url": null, "port": 9000}}), &[]).unwrap();
        assert_eq!((b.network.public_url, b.network.port, b.party), (None, 9000, a.party));
    }
    #[test]
    fn older_files_get_the_current_fields() {
        // The old default becomes automatic; a value chosen by the user is kept.
        for (old, new) in [(6500, json!(null)), (1000, json!(1000))] {
            let mut v = json!({"models": {"min_free_vram_mb": old}});
            upgrade(&mut v);
            assert_eq!(
                (v["models"].get("min_free_vram_mb"), &v["models"]["start_vram_mb"]),
                (None, &new)
            );
        }
        let ruby = |v: Value| {
            let mut u = serde_json::to_value(UiPrefs::default()).unwrap();
            u["lyrics"]["ruby"] = v;
            serde_json::from_value::<UiPrefs>(u).unwrap().lyrics.ruby
        };
        assert_eq!(
            (
                ruby(json!("off")),
                ruby(json!("auto")),
                ruby(json!("always")).len(),
                ruby(json!(["ko"]))
            ),
            (vec![], vec![Lang::Ja], 5, vec![Lang::Ko])
        );
    }
    #[test]
    fn one_compute_host_becomes_a_list() {
        let read = |v: Value| {
            let mut v = json!({"models": v});
            upgrade(&mut v);
            let mut all = serde_json::to_value(s()).unwrap();
            merge(&mut all, &v);
            serde_json::from_value::<AppSettings>(all).unwrap().models
        };
        let m = read(
            json!({"compute_host": {"url": "http://10.0.0.2:7800", "name": "home", "prefer": false, "token": "t"}}),
        );
        assert_eq!(
            (m.compute_hosts, m.prefer_hosts),
            (
                vec![ComputeHost {
                    id: String::new(),
                    url: "http://10.0.0.2:7800".into(),
                    name: "home".into(),
                    token: "t".into()
                }],
                false
            )
        );
        for v in [json!({}), json!({"compute_host": null})] {
            let m = read(v);
            assert_eq!((m.compute_hosts, m.prefer_hosts), (vec![], true));
        }
        // Earlier library settings had no limit
        let mut v = serde_json::to_value(s()).unwrap();
        v["library_host"] = json!({"url": "http://a", "name": "a", "download": "on_demand", "since": 1.0, "token": "t"});
        assert_eq!(
            serde_json::from_value::<AppSettings>(v).unwrap().library_host.unwrap().keep_gb,
            None
        );
    }
    #[test]
    fn compute_hosts_keep_their_tokens_and_stay_paired() {
        let host = |n: usize, token: &str| ComputeHost {
            id: String::new(),
            url: format!("http://10.0.0.{n}"),
            name: "h".into(),
            token: token.into(),
        };
        let mut old = s();
        old.models.compute_hosts = vec![host(1, "a"), host(2, "b")];
        assert!(public(&old).models.compute_hosts.iter().all(|h| h.token.is_empty()));
        let with = |v: Vec<ComputeHost>| {
            let mut n = old.clone();
            n.models.compute_hosts = v;
            keep_pairing(&old, &mut n).map(|_| n.models.compute_hosts)
        };
        assert_eq!(with(vec![host(2, "")]).unwrap(), [host(2, "b")]);
        for bad in [vec![host(3, "")], vec![host(1, "b")]] {
            assert!(with(bad).is_err());
        }
        old.models.compute_hosts = (0..9).map(|n| host(n, "t")).collect();
        assert!(validate(&mut old.clone()).is_err());
        old.models.compute_hosts.truncate(8);
        assert!(validate(&mut old.clone()).is_ok());
        old.models.compute_hosts[7] = host(0, "t");
        assert!(validate(&mut old).is_err());
    }
    #[test]
    fn patch_rejects_typos_and_bad_types() {
        assert!(patch(&s(), &json!({"network": {"prot": 1}}), &[]).is_err());
        assert!(patch(&s(), &json!({"network": {"port": "x"}}), &[]).is_err());
        assert!(patch(&s(), &json!({"network": {"port": null}}), &[]).is_err());
        assert!(
            patch(&s(), &json!({"models": {"overrides": {"asr.zh": "m"}}}), &["models.overrides"])
                .is_ok()
        );
    }
    #[test]
    fn validates_ranges() {
        let mut a = s();
        a.network.https = HttpsMode::SelfSigned;
        a.network.https_port = a.network.port;
        assert!(validate(&mut a).is_err());
        assert!(validate(&mut s()).is_ok());
    }
}
