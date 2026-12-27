//! 邀請連結：把一個只給通道用的監聽埠接到外面，並一直確認外面真的連得到。
//!
//! 通道從 127.0.0.1 連進來，和坐在主機前的人看起來一樣，所以另外開一個埠。從那裡進來的一律是外面的人，
//! 見 [`crate::security::Peer::of`]。只在有線上房間時開著。
use crate::{
    error::{ApiResult, AppError},
    net,
    services::LinkEvent,
    state::{App, AppState},
    util::{hex, random_bytes, sha256_hex},
};
use kara_core::*;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, RwLock},
    time::Duration,
};
use tokio::{task::JoinSet, time::Instant};
use tokio_util::sync::CancellationToken;

/// 標記從通道進來的要求，並記著目前的主機名稱。網址還沒確定時誰都進不來。
#[derive(Clone, Default)]
pub struct Through(Arc<RwLock<Option<String>>>);
impl Through {
    pub fn is(&self, host: &str) -> bool {
        self.0
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .as_deref()
            .is_some_and(|h| h.eq_ignore_ascii_case(host))
    }
    fn set(&self, host: Option<String>) {
        *self.0.write().unwrap_or_else(|e| e.into_inner()) = host;
    }
}

/// 各步驟等多久。測試時縮短。
#[derive(Clone, Copy)]
pub struct Pace {
    /** 等對方給網址 */
    pub announce: Duration,
    /** 有網址後過多久才第一次確認 */
    pub first: Duration,
    /** 有網址後等通道接上，接上後再等它連得到 */
    pub settle: Duration,
    pub retry: Duration,
    /** 正常時多久確認一次 */
    pub watch: Duration,
    pub rooms: Duration,
    /** 比這更快結束的失敗通常再試就好 */
    pub brief: Duration,
    /** 重新啟動前等多久，每次加倍 */
    pub rest: Duration,
}
impl Default for Pace {
    fn default() -> Self {
        let s = Duration::from_secs;
        Self {
            announce: s(40),
            first: s(5),
            settle: s(60),
            retry: s(3),
            watch: s(30),
            rooms: s(2),
            brief: s(20),
            rest: s(2),
        }
    }
}
/// 連續幾次沒有回應才說有問題；再到幾次就重新建立。
const MISSES: (u32, u32) = (3, 12);

#[derive(Default)]
struct State {
    status: LinkStatus,
    id: u64,
    run: Option<CancellationToken>,
}
pub struct Tunnel {
    state: Mutex<State>,
    secret: [u8; 32],
}
impl Default for Tunnel {
    fn default() -> Self {
        Self { state: Mutex::default(), secret: random_bytes() }
    }
}

/// 沒辦法繼續的原因與細節。
type Trouble = (LinkProblem, Option<String>);
enum End {
    /** 房主關掉，或房間都關了 */
    Closed,
    Lost {
        why: Trouble,
        ready: bool,
    },
}

impl Tunnel {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn status(&self) -> LinkStatus {
        self.state().status.clone()
    }
    pub fn url(&self) -> Option<String> {
        self.state().status.url.clone()
    }
    pub fn active(&self) -> bool {
        self.state().run.is_some()
    }
    /// 只有這台答得出來，用來確認網址連到的是自己。
    pub fn proof(&self, nonce: &str) -> String {
        sha256_hex(&[&self.secret[..], nonce.as_bytes()].concat())
    }
    /// 只有這一次開啟還有效時才改。
    fn set(&self, app: &App, id: u64, f: impl FnOnce(&mut LinkStatus)) {
        let mut g = self.state();
        if g.id != id || g.run.is_none() {
            return;
        }
        let old = g.status.url.clone();
        f(&mut g.status);
        if g.status.url != old {
            app.info.notify_one();
        }
    }
    /// 關閉。沒有開著也可以呼叫。
    pub fn stop(&self, app: &App) {
        let mut g = self.state();
        if let Some(c) = g.run.take() {
            c.cancel();
        }
        g.id += 1;
        g.status = LinkStatus::default();
        app.info.notify_one();
    }
    fn finish(&self, app: &App, id: u64, why: Option<Trouble>) {
        let mut g = self.state();
        if g.id != id {
            return;
        }
        g.run = None;
        g.status = why
            .map(|(problem, detail)| LinkStatus {
                state: LinkState::Failed,
                problem: Some(problem),
                detail,
                ..Default::default()
            })
            .unwrap_or_default();
        app.info.notify_one();
    }
}

fn rooms_open(app: &App) -> bool {
    app.rooms.all().iter().any(|r| !r.is_local)
}

/// 開始建立連結並立即返回，進度從 `status` 看。`download` 是房主看過要下載什麼並同意了。
pub async fn start(app: &AppState, download: bool) -> ApiResult<LinkStatus> {
    if app.tunnel.active() {
        return Ok(app.tunnel.status());
    }
    if !rooms_open(app) {
        return Err(AppError::conflict("open an online room first"));
    }
    if app.db.read(crate::profiles::short_owner_pin).await? {
        return Err(crate::profiles::too_short());
    }
    let program = app.services.link.program().await;
    let mut g = app.tunnel.state();
    if g.run.is_some() {
        return Ok(g.status.clone());
    }
    let tool = program.is_none().then(|| app.services.link.tool());
    if tool.is_some() && !download {
        g.status = LinkStatus { state: LinkState::NeedsDownload, tool, ..Default::default() };
        return Ok(g.status.clone());
    }
    let cancel = app.shutdown.child_token();
    g.id += 1;
    g.run = Some(cancel.clone());
    g.status = LinkStatus {
        state: if tool.is_some() { LinkState::Downloading } else { LinkState::Starting },
        tool,
        ..Default::default()
    };
    let (a, id, status) = (app.clone(), g.id, g.status.clone());
    app.spawn(async move {
        // 不論怎麼結束，監聽埠都要跟著關。
        let _end = cancel.clone().drop_guard();
        let r = attend(&a, id, &cancel, program).await;
        if let Err((p, d)) = &r {
            tracing::warn!("invite link: {p:?} {}", d.as_deref().unwrap_or_default());
        }
        a.tunnel.finish(&a, id, r.err());
    });
    Ok(status)
}

async fn attend(
    app: &AppState,
    id: u64,
    cancel: &CancellationToken,
    program: Option<PathBuf>,
) -> Result<(), Trouble> {
    let program = match program {
        Some(p) => p,
        None => {
            let progress = |x: f32| {
                app.tunnel.set(app, id, |s| {
                    if let Some(t) = &mut s.tool {
                        (t.state, t.progress) = (ModelState::Downloading, x);
                    }
                })
            };
            tokio::select! {
                r = app.services.link.download(&progress, cancel) => r.map_err(|e| (if e.code == ErrorCode::UnsupportedFormat { LinkProblem::Unsupported } else { LinkProblem::DownloadFailed }, Some(e.message)))?,
                () = cancel.cancelled() => return Ok(()),
            }
        }
    };
    let host = Through::default();
    let port = net::serve_tunnel(app, host.clone(), cancel)
        .map_err(|e| (LinkProblem::Stopped, Some(e)))?;
    let pace = app.services.link.pace();
    let (mut tries, mut known) = (0u32, false);
    loop {
        host.set(None);
        app.tunnel.set(app, id, |s| {
            *s = LinkStatus { state: LinkState::Starting, changed: known, ..Default::default() }
        });
        let began = Instant::now();
        let End::Lost { why, ready } = once(app, id, cancel, &program, port, &host, known).await
        else {
            return Ok(());
        };
        tracing::info!("invite link lost: {why:?}");
        known |= ready;
        tries = if ready && began.elapsed() > Duration::from_secs(60) { 1 } else { tries + 1 };
        // 被限制次數時再試只會更久；從來沒成功過又等了很久時早點說明原因。
        if why.0 == LinkProblem::Busy
            || tries
                > if known {
                    5
                } else if began.elapsed() < pace.brief {
                    3
                } else {
                    0
                }
        {
            return Err(why);
        }
        tokio::select! { () = cancel.cancelled() => return Ok(()), () = tokio::time::sleep(pace.rest * 2u32.pow(tries - 1)) => {} }
    }
}

async fn once(
    app: &AppState,
    id: u64,
    cancel: &CancellationToken,
    program: &std::path::Path,
    port: u16,
    host: &Through,
    changed: bool,
) -> End {
    let pace = app.services.link.pace();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let stop = cancel.child_token();
    let _end = stop.clone().drop_guard();
    let say = move |e| {
        let _ = tx.send(e);
    };
    let mut run = std::pin::pin!(app.services.link.run(program, port, &stop, &say));
    let mut checks: JoinSet<Result<(), LinkProblem>> = JoinSet::new();
    let mut rooms = tokio::time::interval(pace.rooms);
    let (mut url, mut joined, mut ready, mut misses) = (None::<String>, false, false, 0u32);
    let mut trouble: Option<(LinkProblem, String)> = None;
    let mut limit = Instant::now() + pace.announce;
    let mut next = None::<Instant>;
    loop {
        let lost = |p: LinkProblem| End::Lost {
            why: (trouble.as_ref().map_or(p, |t| t.0), trouble.as_ref().map(|t| t.1.clone())),
            ready,
        };
        tokio::select! {
            () = cancel.cancelled() => return End::Closed,
            r = &mut run => {
                // 結束前最後幾行說明了原因。
                while let Ok(e) = rx.try_recv() { if let LinkEvent::Trouble(p, d) = e { trouble = Some((p, d)); } }
                let (p, d) = trouble.unwrap_or_else(|| (LinkProblem::Stopped, r.err().map_or_else(|| "the program ended".into(), |e| e.message)));
                return End::Lost { why: (p, Some(d)), ready };
            }
            Some(e) = rx.recv() => match e {
                LinkEvent::Url(u) => {
                    // 先讓這個名稱進得來，從外面確認時才會有回應。
                    host.set(url::Url::parse(&u).ok().and_then(|u| u.host_str().map(str::to_string)));
                    (url, limit, next) = (Some(u), Instant::now() + pace.settle, Some(Instant::now() + pace.first));
                }
                LinkEvent::Joined => (joined, trouble, limit) = (true, None, Instant::now() + pace.settle),
                LinkEvent::Trouble(p, d) => trouble = Some((p, d)),
            },
            _ = rooms.tick() => if !rooms_open(app) { return End::Closed; },
            () = tokio::time::sleep_until(limit), if !ready => return if url.is_none() { lost(LinkProblem::NoInternet) } else if joined { End::Lost { why: (LinkProblem::NotAnswering, None), ready } } else { lost(LinkProblem::Blocked) },
            () = tokio::time::sleep_until(next.unwrap_or(limit)), if next.is_some() => {
                next = None;
                let (a, u) = (app.clone(), url.clone().unwrap_or_default());
                checks.spawn(async move { ask(&a, &u, true).await });
            }
            Some(r) = checks.join_next() => {
                let now = Instant::now();
                match r.unwrap_or(Err(LinkProblem::NotAnswering)) {
                    Ok(()) => {
                        (ready, misses, next) = (true, 0, Some(now + pace.watch));
                        app.tunnel.set(app, id, |s| *s = LinkStatus { state: LinkState::Ready, url: url.clone(), changed, ..Default::default() });
                    }
                    Err(p) if ready => {
                        misses += 1;
                        next = Some(now + (pace.watch / 3).max(pace.retry));
                        // 工具會自己重新連線，網址不變，所以留著網址等一會兒。
                        if misses == MISSES.0 { app.tunnel.set(app, id, |s| (s.state, s.problem) = (LinkState::Failed, Some(p))); }
                        if misses >= MISSES.1 { return End::Lost { why: (p, None), ready }; }
                    }
                    Err(_) => next = Some(now + pace.retry),
                }
            }
        }
    }
}

/// 從外面連 `url`，確認回答的是這台。
pub async fn ask(app: &AppState, url: &str, quick: bool) -> Result<(), LinkProblem> {
    let nonce = hex(&random_bytes::<16>());
    let said = app.services.link.ask(url, &nonce, quick).await?;
    if crate::security::same(said.as_bytes(), app.tunnel.proof(&nonce).as_bytes()) {
        Ok(())
    } else {
        Err(LinkProblem::NotThisServer)
    }
}
