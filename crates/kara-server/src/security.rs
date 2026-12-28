//! Origin checks, identity, rate limits and security headers.
use crate::{
    config::Range,
    error::{ApiResult, AppError},
    profiles,
    state::{App, AppState},
    tunnel::Through,
};
use axum::{
    extract::{ConnectInfo, FromRequestParts, Request, State},
    http::{HeaderMap, HeaderValue, Method, header, request::Parts},
    middleware::Next,
    response::{IntoResponse, Response},
};
use kara_core::*;
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::Mutex,
    time::Instant,
};

pub const COOKIE: &str = "kara_token";
/// Set by the listener to indicate that the connection went through TLS.
#[derive(Clone, Copy)]
pub struct Secure(pub bool);

pub fn canonical(ip: IpAddr) -> IpAddr {
    ip.to_canonical()
}
/// A local network, loopback or Tailscale address.
pub fn is_private(ip: IpAddr) -> bool {
    match canonical(ip) {
        IpAddr::V4(v) => {
            v.is_private()
                || v.is_loopback()
                || v.is_link_local()
                || (v.octets()[0] == 100 && (64..128).contains(&v.octets()[1]))
        }
        IpAddr::V6(v) => {
            v.is_loopback()
                || (v.segments()[0] & 0xfe00) == 0xfc00
                || (v.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Peer {
    /// Many people share this address, so there is no telling who it is: a raw TCP tunnel, a Docker
    /// gateway.
    pub shared: bool,
    /// The address used for rate limiting.
    pub ip: IpAddr,
    /// Operating on this very machine (not forwarded by a reverse proxy).
    pub local: bool,
    pub lan: bool,
    pub secure: bool,
    /// Came in through an invite link.
    pub tunnel: bool,
}
fn split_host(h: &str) -> &str {
    if let Some(r) = h.strip_prefix('[') {
        return r.split(']').next().unwrap_or(r);
    }
    h.rsplit_once(':').map_or(h, |(a, b)| if b.bytes().all(|x| x.is_ascii_digit()) { a } else { h })
}
fn host_of(headers: &HeaderMap, uri: &axum::http::Uri) -> Option<String> {
    // HTTP/2 uses :authority instead of Host.
    uri.authority()
        .map(|a| a.as_str().to_string())
        .or_else(|| headers.get(header::HOST)?.to_str().ok().map(str::to_string))
        .map(|h| h.to_ascii_lowercase())
}
fn loopback_name(h: &str) -> bool {
    h == "localhost"
        || h.ends_with(".localhost")
        || h.parse::<IpAddr>().is_ok_and(|i| canonical(i).is_loopback())
}

/// The source recorded by reverse proxies: walk back from the last hop, skipping proxies that are
/// also trusted.
fn forwarded_for(h: &HeaderMap, proxy: impl Fn(IpAddr) -> bool) -> Option<IpAddr> {
    let all = h
        .get_all("x-forwarded-for")
        .iter()
        .map(|v| v.to_str().ok())
        .collect::<Option<Vec<_>>>()?
        .join(",");
    for v in all.rsplit(',').map(str::trim) {
        let ip = v
            .parse::<IpAddr>()
            .ok()
            .or_else(|| v.parse::<SocketAddr>().ok().map(|a| a.ip()))
            .map(canonical)?;
        if !proxy(ip) {
            return Some(ip);
        }
    }
    None
}
impl Peer {
    /// Neither on the host nor on the same network.
    pub fn outside(&self) -> bool {
        !self.local && !self.lan
    }
    /// A marker for one source, used for rate and count limits. Public IPv6 is counted by the whole
    /// /64, because one person usually has a whole block.
    pub fn key(&self) -> String {
        match self.ip {
            IpAddr::V6(v) if !is_private(self.ip) => {
                let s = v.segments();
                format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
            }
            ip => ip.to_string(),
        }
    }
    pub fn of(parts: &Parts, trust_local: bool, proxies: &[Range], many: &[Range]) -> Self {
        // The tunnel connects from 127.0.0.1, but the other end is an outsider, whatever other
        // settings say. Cloudflare fills in the address, replacing any the visitor sends.
        // The normal listeners do not use this header, since anyone can put anything in it.
        if parts.extensions.get::<Through>().is_some() {
            let mut v = parts.headers.get_all("cf-connecting-ip").iter();
            let ip = v
                .next()
                .filter(|_| v.next().is_none())
                .and_then(|x| x.to_str().ok()?.trim().parse::<IpAddr>().ok())
                .map(canonical)
                .filter(|i| !i.is_unspecified());
            return Self {
                ip: ip.unwrap_or(IpAddr::from([0, 0, 0, 0])),
                shared: ip.is_none(),
                local: false,
                lan: false,
                secure: true,
                tunnel: true,
            };
        }
        let addr = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| canonical(c.0.ip()))
            .unwrap_or(IpAddr::from([0, 0, 0, 0]));
        let h = &parts.headers;
        let forwarded = [
            "x-forwarded-for",
            "forwarded",
            "x-real-ip",
            "cf-connecting-ip",
            "tailscale-user-login",
            "x-forwarded-host",
        ]
        .iter()
        .any(|k| h.contains_key(*k));
        let host_local = host_of(h, &parts.uri).is_some_and(|x| loopback_name(split_host(&x)));
        // Addresses shared by many people (a Docker gateway, a raw TCP tunnel on another computer)
        // do not identify anyone and cannot be treated as proxies.
        let crowd = |ip: IpAddr| many.iter().any(|r| r.contains(ip));
        let proxy = |ip: IpAddr| !crowd(ip) && proxies.iter().any(|r| r.contains(ip));
        // Only use sources forwarded by known reverse proxies; treat as external when it cannot be
        // determined.
        let trusted = (trust_local && addr.is_loopback() && !crowd(addr)) || proxy(addr);
        let ip = if trusted && forwarded {
            forwarded_for(h, proxy).unwrap_or(IpAddr::from([0, 0, 0, 0]))
        } else {
            addr
        };
        // An unrecognized proxy: the address is the proxy's, not the user's. A raw TCP tunnel
        // always connects from 127.0.0.1.
        let shared = ip.is_loopback() && (forwarded || !trust_local)
            || trusted && forwarded && ip.is_unspecified()
            || crowd(ip);
        let hidden = (forwarded && !trusted) || shared;
        let https = parts.extensions.get::<Secure>().is_some_and(|s| s.0)
            || (trusted && h.get("x-forwarded-proto").is_some_and(|v| v == "https"));
        Self {
            ip,
            local: trust_local && addr.is_loopback() && !forwarded && !shared && host_local,
            lan: is_private(ip) && !hidden,
            secure: https,
            shared,
            tunnel: false,
        }
    }
}

impl App {
    fn host_allowed(&self, host: &str) -> bool {
        let h = split_host(host);
        if let Ok(ip) = h.parse::<IpAddr>() {
            return is_private(ip) || self.net.is_own(ip);
        }
        if loopback_name(h)
            || h == "karaoke.local"
            || self.cfg.allow_hosts.iter().any(|a| a.eq_ignore_ascii_case(h))
            || self.net.is_own_name(h)
        {
            return true;
        }
        self.settings()
            .network
            .public_url
            .as_deref()
            .and_then(|u| url::Url::parse(u).ok())
            .and_then(|u| u.host_str().map(|x| x.eq_ignore_ascii_case(h)))
            .unwrap_or(false)
    }
    fn origin_allowed(&self, origin: &str, host: &str) -> bool {
        if self.cfg.allow_origins.iter().any(|o| o == origin) {
            return true;
        }
        let Ok(u) = url::Url::parse(origin) else { return false };
        let Some(h) = u.host_str() else { return false };
        let dev = self.cfg.demo.is_some() || self.cfg.dev_proxy.is_some();
        if dev && loopback_name(h) {
            return true;
        }
        let port = u.port().map(|p| format!(":{p}")).unwrap_or_default();
        let default = match u.scheme() {
            "http" => ":80",
            "https" => ":443",
            _ => return false,
        };
        let same = format!("{h}{port}") == host
            || format!("{h}{port}") == host.strip_suffix(default).unwrap_or(host);
        // A reverse proxy may rewrite Host; the configured public URL is always accepted.
        same || self
            .settings()
            .network
            .public_url
            .as_deref()
            .and_then(|p| url::Url::parse(p).ok())
            .is_some_and(|p| p.origin() == u.origin())
    }
}

/// Outermost layer: Host allowlist (against DNS rebinding), Origin check (against cross-site
/// requests), security headers.
pub async fn guard(State(app): State<AppState>, req: Request, next: Next) -> Response {
    let Some(host) = host_of(req.headers(), req.uri()) else {
        return AppError::invalid("missing Host header").into_response();
    };
    let through = req.extensions().get::<Through>().cloned();
    if let Some(t) = &through {
        let path = req.uri().path();
        // First-time setup can only be done at home. `Peer` has already blocked it; block it again
        // here.
        if !t.is(&host)
            || path.trim_end_matches('/') == "/api/v1/setup" && req.method() != Method::GET
        {
            return AppError::forbidden("not available through this link").into_response();
        }
    } else if !app.host_allowed(&host) {
        tracing::warn!("rejected host {host:?}");
        return AppError::forbidden(
            "this host name is not allowed; set network.public_url or --allow-host",
        )
        .into_response();
    }
    let ws = req.headers().get(header::UPGRADE).is_some();
    let changes = !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    if ws || changes {
        let ok = match req.headers().get(header::ORIGIN).map(|o| o.to_str()) {
            Some(Ok(o)) if through.is_some() => o.eq_ignore_ascii_case(&format!("https://{host}")),
            Some(Ok(o)) => app.origin_allowed(&o.to_ascii_lowercase(), &host),
            Some(Err(_)) => false,
            // Non-browser programs have no Origin; cross-site browser requests carry
            // Sec-Fetch-Site.
            None => req.headers().get("sec-fetch-site").is_none_or(|v| v != "cross-site"),
        };
        if !ok {
            return AppError::forbidden("origin not allowed").into_response();
        }
    }
    let api = req.uri().path().starts_with("/api/");
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    h.insert(
        "permissions-policy",
        HeaderValue::from_static("microphone=(self), camera=(self), geolocation=()"),
    );
    h.entry(header::X_FRAME_OPTIONS).or_insert(HeaderValue::from_static("SAMEORIGIN"));
    if through.is_some() {
        h.insert(header::STRICT_TRANSPORT_SECURITY, HeaderValue::from_static("max-age=604800"));
        h.insert("x-robots-tag", HeaderValue::from_static("noindex, nofollow"));
    }
    if api {
        h.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
    }
    res
}

/// The current requester. `profile` is None when not signed in.
pub struct Auth {
    pub profile: Option<Profile>,
    pub token_hash: Option<String>,
    pub peer: Peer,
    pub setup_code: Option<String>,
    /** A value means it is an API token */
    pub scope: Option<profiles::Scope>,
}

pub fn cookie_token(h: &HeaderMap) -> Option<String> {
    h.get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|p| p.trim().strip_prefix(COOKIE)?.strip_prefix('=').map(str::to_string))
}
impl FromRequestParts<AppState> for Auth {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, app: &AppState) -> Result<Self, AppError> {
        let peer = app.cfg.peer(parts);
        let bearer = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(str::to_string);
        let explicit = bearer.is_some();
        let found = match bearer.or_else(|| cookie_token(&parts.headers)) {
            Some(t) => profiles::authenticate(app, t.trim()).await?,
            None => None,
        };
        // An explicitly supplied invalid token is an error; an expired cookie is treated as not
        // signed in.
        if explicit && found.is_none() {
            return Err(AppError::unauthorized());
        }
        let scope = found.as_ref().and_then(|f| f.scope);
        if scope == Some(profiles::Scope::Read)
            && !matches!(parts.method, Method::GET | Method::HEAD)
        {
            return Err(AppError::forbidden("this token can only read"));
        }
        let (profile, token_hash) = found.map(|f| (f.profile, f.hash)).unzip();
        let setup_code =
            parts.headers.get("x-setup-code").and_then(|v| v.to_str().ok()).map(str::to_string);
        Ok(Self { profile, token_hash, peer, setup_code, scope })
    }
}
impl Auth {
    /// The rate limit marker. When many people share one address, signed-in users are counted by
    /// account.
    pub fn key(&self) -> String {
        match &self.profile {
            Some(p) if self.peer.shared => format!("id:{}", p.id),
            _ => self.peer.key(),
        }
    }
    pub fn role(&self) -> Option<Role> {
        self.profile.as_ref().map(|p| p.role)
    }
    pub fn id(&self) -> Option<&str> {
        self.profile.as_ref().map(|p| p.id.as_str())
    }
    pub fn login(&self) -> ApiResult<&Profile> {
        self.profile.as_ref().ok_or_else(AppError::unauthorized)
    }
    /// Signed in (including guests), or operating on the host itself.
    pub fn reader(&self) -> ApiResult<()> {
        if self.peer.local || self.profile.is_some() {
            Ok(())
        } else {
            Err(AppError::unauthorized())
        }
    }
    pub fn member(&self) -> ApiResult<&Profile> {
        let p = self.login()?;
        if p.pending {
            Err(AppError::new(ErrorCode::ApprovalPending, "waiting for the owner"))
        } else if p.role == Role::Guest {
            Err(AppError::forbidden("members only"))
        } else {
            Ok(p)
        }
    }
    /// Signed in in person, not with an API token. Used for managing accounts and the tokens
    /// themselves.
    pub fn person(&self) -> ApiResult<&Profile> {
        let p = self.login()?;
        if self.scope.is_some() { Err(AppError::forbidden("sign in to do this")) } else { Ok(p) }
    }
    pub fn owner(&self) -> ApiResult<&Profile> {
        let p = self.login()?;
        if p.role == Role::Owner { Ok(p) } else { Err(AppError::forbidden("owner only")) }
    }
    /// During first-time setup: on this machine, or with the correct setup code.
    pub fn setup(&self, app: &App, code: Option<&str>) -> ApiResult<()> {
        if app.settings().setup_done {
            return Err(AppError::conflict("setup is already done"));
        }
        if self.peer.tunnel {
            return Err(AppError::forbidden("not available through this link"));
        }
        if self.peer.local {
            return Ok(());
        }
        app.limiter.check(&format!("setup:{}", self.peer.key()), 10, 600.0)?;
        let given = code.or(self.setup_code.as_deref()).map(|c| c.trim().to_ascii_uppercase());
        match (given, app.setup_code()) {
            (Some(g), Some(c)) if same(g.as_bytes(), c.as_bytes()) => {
                app.limiter.reset(&format!("setup:{}", self.peer.key()));
                Ok(())
            }
            (None, _) => Err(AppError::unauthorized()),
            _ => {
                if app.limiter.check("setup:all", 30, 600.0).is_err() {
                    app.limiter.reset("setup:all");
                    app.rotate_setup_code();
                }
                Err(AppError::forbidden("wrong setup code"))
            }
        }
    }
    pub fn owner_or_setup(&self, app: &App) -> ApiResult<()> {
        if app.settings().setup_done { self.owner().map(|_| ()) } else { self.setup(app, None) }
    }
}
/// Constant-time comparison.
pub fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |x, (p, q)| x | (p ^ q)) == 0
}

/// The number of open WebSockets, counted by source and account.
#[derive(Default)]
pub struct Sockets(Mutex<HashMap<String, u32>>);
/// Guests: the maximum connections for the same address and account. Other accounts only count
/// against the account itself.
const PER_ADDRESS: u32 = 64;
/// When everyone shares one address (raw TCP tunnel). Outsiders are all signed in and are also
/// subject to the per-account limit.
const PER_SHARED: u32 = 160;
const PER_GUEST: u32 = 8;
const PER_MEMBER: u32 = 24;
/// A connection slot in use, returned automatically when it ends.
pub struct Slot {
    app: AppState,
    keys: Vec<String>,
}
impl Slot {
    /// The stage, the owner and the person at the host are not limited; members are not limited by
    /// address and can get in even when guests fill it up.
    pub fn take(
        app: &AppState,
        peer: &Peer,
        profile: Option<&Profile>,
        kind: ClientKind,
    ) -> ApiResult<Self> {
        let role = profile.map_or(Role::Guest, |p| p.role);
        let free = kind == ClientKind::Stage || role == Role::Owner || peer.local;
        let mut keys = vec![];
        if role == Role::Guest && !free {
            keys.push((
                format!("ip:{}", peer.key()),
                if peer.shared { PER_SHARED } else { PER_ADDRESS },
            ));
        }
        if let Some(p) = profile.filter(|_| !free) {
            keys.push((
                format!("id:{}", p.id),
                if role == Role::Guest { PER_GUEST } else { PER_MEMBER },
            ));
        }
        let mut m = app.sockets.0.lock().unwrap_or_else(|e| e.into_inner());
        if keys.iter().any(|(k, max)| m.get(k).is_some_and(|n| n >= max)) {
            return Err(AppError::new(ErrorCode::TooManyConnections, "too many open connections"));
        }
        for (k, _) in &keys {
            *m.entry(k.clone()).or_default() += 1;
        }
        drop(m);
        Ok(Self { app: app.clone(), keys: keys.into_iter().map(|k| k.0).collect() })
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        let mut m = self.app.sockets.0.lock().unwrap_or_else(|e| e.into_inner());
        for k in &self.keys {
            if let Some(n) = m.get_mut(k) {
                *n -= 1;
                if *n == 0 {
                    m.remove(k);
                }
            }
        }
    }
}

/// Failure count, locked until when, and last failure.
type Locks = HashMap<String, (u32, Option<Instant>, Instant)>;
/// Rate limits counted in memory. A restart resets them.
#[derive(Default)]
pub struct Limiter {
    hits: Mutex<HashMap<String, (f64, Instant)>>,
    locks: Mutex<Locks>,
}
impl Limiter {
    /// Leaky bucket: `burst` uses can be spent at once, then recover gradually over `window`
    /// seconds.
    pub fn check(&self, key: &str, burst: u32, window: f64) -> ApiResult<()> {
        let mut m = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if m.len() > 20_000 {
            m.retain(|_, (_, t)| t.elapsed().as_secs() < 900);
        }
        let e = m.entry(key.into()).or_insert((0.0, now));
        e.0 = (e.0 - now.duration_since(e.1).as_secs_f64() * burst as f64 / window).max(0.0);
        e.1 = now;
        if e.0 + 1.0 > burst as f64 {
            return Err(AppError::new(ErrorCode::RateLimited, "too many requests"));
        }
        e.0 += 1.0;
        Ok(())
    }
    /// Give one use back, for attempts later found not to count.
    pub fn refund(&self, key: &str) {
        if let Some(e) = self.hits.lock().unwrap_or_else(|e| e.into_inner()).get_mut(key) {
            e.0 = (e.0 - 1.0).max(0.0);
        }
    }
    pub fn reset(&self, key: &str) {
        self.hits.lock().unwrap_or_else(|e| e.into_inner()).remove(key);
    }
    /// Record a try before guessing a PIN, so no amount of simultaneous guesses gets extra ones.
    /// From the 5th, lock for 30 seconds, doubling each time, up to 15 minutes; a correct guess
    /// clears it with `succeed`.
    pub fn attempt(&self, key: &str) -> ApiResult<()> {
        let mut m = self.locks.lock().unwrap_or_else(|e| e.into_inner());
        if m.len() > 20_000 {
            m.retain(|_, l| l.2.elapsed().as_secs() < 3600);
        }
        let l = m.entry(key.into()).or_insert((0, None, Instant::now()));
        if let Some(d) = l.1.and_then(|u| u.checked_duration_since(Instant::now())) {
            return Err(AppError::new(
                ErrorCode::RateLimited,
                format!("locked for {} seconds", d.as_secs() + 1),
            ));
        }
        if l.2.elapsed().as_secs() > 3600 {
            l.0 = 0;
        }
        l.0 += 1;
        l.2 = Instant::now();
        if l.0 >= 5 {
            l.1 = Some(
                Instant::now()
                    + std::time::Duration::from_secs((30u64 << (l.0 - 5).min(5)).min(900)),
            );
        }
        Ok(())
    }
    pub fn succeed(&self, key: &str) {
        self.locks.lock().unwrap_or_else(|e| e.into_inner()).remove(key);
    }
    /// The owner changed someone's PIN: a lockout from wrong guesses of the old PIN no longer means
    /// anything.
    pub fn forgive(&self, profile: &str) {
        let start = format!("pin:{profile}:");
        self.locks.lock().unwrap_or_else(|e| e.into_inner()).retain(|k, _| !k.starts_with(&start));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_hosts() {
        assert_eq!(split_host("localhost:7800"), "localhost");
        assert_eq!(split_host("[::1]:7800"), "::1");
        assert_eq!(split_host("192.168.1.2"), "192.168.1.2");
        assert!(
            loopback_name("127.0.0.1")
                && loopback_name("::1")
                && !loopback_name("localhost.evil.com")
        );
    }
    #[test]
    fn private_ranges() {
        for (ip, want) in [
            ("192.168.0.4", true),
            ("100.100.1.1", true),
            ("100.128.1.1", false),
            ("8.8.8.8", false),
            ("fe80::1", true),
            ("::ffff:10.0.0.1", true),
        ] {
            assert_eq!(is_private(ip.parse().unwrap()), want, "{ip}");
        }
    }
    #[test]
    fn limiter_and_lockout() {
        let l = Limiter::default();
        for _ in 0..3 {
            l.check("a", 3, 60.0).unwrap();
        }
        assert!(l.check("a", 3, 60.0).is_err() && l.check("b", 3, 60.0).is_ok());
        l.refund("a");
        assert!(l.check("a", 3, 60.0).is_ok());
        for _ in 0..5 {
            l.attempt("p").unwrap();
        }
        assert!(l.attempt("p").is_err());
        l.succeed("p");
        assert!(l.attempt("p").is_ok());
    }
    fn peer(
        addr: &str,
        headers: &[(&'static str, &str)],
        trust_local: bool,
        proxies: &[&str],
    ) -> Peer {
        let list = |v: &[&str]| v.iter().map(|x| x.parse().unwrap()).collect::<Vec<Range>>();
        let mut r = Request::builder().uri("/").header("host", "localhost");
        for (k, v) in headers {
            r = r.header(*k, *v);
        }
        let mut p = r.body(axum::body::Body::empty()).unwrap().into_parts().0;
        p.extensions.insert(ConnectInfo(SocketAddr::new(addr.parse().unwrap(), 1)));
        Peer::of(&p, trust_local, &list(proxies), &list(&["172.30.78.1"]))
    }
    #[test]
    fn who_is_on_the_home_network() {
        let xff = |v| [("x-forwarded-for", v)];
        let lan = |a, h: &[_], t, p: &[_]| peer(a, h, t, p).lan;
        assert!(
            peer("127.0.0.1", &[], true, &[]).local
                && lan("192.168.1.7", &[], true, &[])
                && !lan("8.8.8.8", &[], true, &[])
        );
        // A reverse proxy on this machine
        assert!(
            lan("127.0.0.1", &xff("192.168.1.7"), true, &[])
                && !lan("127.0.0.1", &xff("8.8.8.8"), true, &[])
                && !lan("127.0.0.1", &xff("127.0.0.1"), true, &[])
        );
        // Raw TCP tunnel: no header counts
        for h in [&[][..], &xff("192.168.1.7")] {
            let p = peer("127.0.0.1", h, false, &[]);
            assert!(!p.lan && !p.local && p.ip.is_loopback());
        }
        assert!(
            !lan("127.0.0.1", &[], false, &["127.0.0.1"])
                && lan("127.0.0.1", &xff("192.168.1.7"), false, &["127.0.0.1"])
        );
        // A proxy in another container: not on the LAN unless listed; its forwarded address is read
        // only when listed
        assert!(
            !lan("172.30.78.2", &xff("8.8.8.8"), true, &[])
                && !lan("172.30.78.2", &xff("192.168.1.7"), true, &[])
        );
        let p = peer(
            "172.30.78.2",
            &[("x-forwarded-for", "192.168.9.9, 8.8.8.8"), ("x-forwarded-proto", "https")],
            true,
            &["172.30.78.0/24"],
        );
        assert!(!p.lan && p.secure && p.ip.to_string() == "8.8.8.8");
        assert!(lan("172.30.78.2", &xff("192.168.1.7"), true, &["172.30.78.0/24"]));
        // Docker Desktop sees the gateway as the source, so there is no telling who it is
        assert!(
            !lan("172.30.78.2", &xff("172.30.78.1"), true, &["172.30.78.2"])
                && peer("172.30.78.2", &xff("172.30.78.1"), true, &["172.30.78.2"]).shared
        );
        // The same for someone connecting straight from the gateway, who must not be able to change
        // their source with a header, even when the proxy list covers the gateway
        for (h, by) in [
            (&[][..], "172.30.78.2"),
            (&xff("192.168.1.7"), "172.30.78.2"),
            (&xff("192.168.1.7"), "172.30.78.0/24"),
        ] {
            let p = peer("172.30.78.1", h, true, &[by]);
            assert!(!p.lan && !p.local && p.shared && p.ip.to_string() == "172.30.78.1");
        }
        assert!(
            !lan("172.30.78.2", &xff("172.30.78.1"), true, &["172.30.78.0/24"])
                && !lan("172.30.78.2", &xff("oops"), true, &["172.30.78.0/24"])
        );
    }
    #[test]
    fn address_ranges_and_keys() {
        let has = |r: &str, ip: &str| r.parse::<Range>().unwrap().contains(ip.parse().unwrap());
        assert!(
            has("10.1.0.0/16", "10.1.255.1")
                && !has("10.1.0.0/16", "10.2.0.1")
                && has("10.1.2.3", "::ffff:10.1.2.3")
                && has("fd00::/8", "fd12::1")
                && !has("::/0", "10.0.0.1")
        );
        for bad in ["x", "10.0.0.0/33", "10.0.0.0/", "caddy"] {
            assert!(bad.parse::<Range>().is_err(), "{bad}");
        }
        let key = |a| peer(a, &[], true, &[]).key();
        assert!(
            key("2001:db8:1:2::5") == key("2001:db8:1:2:9::6")
                && key("2001:db8:1:2::5") != key("2001:db8:1:3::5")
                && key("fe80::1") != key("fe80::2")
        );
    }
}
