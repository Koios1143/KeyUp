//! Reads the names of a song out of a video title, file name and description with a small language
//! model.
//!
//! The text comes from strangers. Whatever it says, the answer can only be a [`TitleAnswer`]: names
//! and search phrases copied from the text itself. Callers use them for searching and as
//! suggestions, nothing else.

mod ground;
mod server;

pub use ground::ground;
pub use server::{LlamaRuntime, Runtime, Server};

use crate::{GpuGate, MlError, ModelStore, Result, TaskCtx, models::ModelSpec};
use kara_core::{ModelSettings, ModelState, ModelTier};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use server::Live;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    },
    time::Duration,
};
use tokio::time::Instant;

pub const TASK: &str = "titles";
/// The program that runs the model, installed along with it.
pub const RUNTIME_TASK: &str = "titles.runtime";

/// Loading and warming up happen during the download as a rule, so they have a limit of their own.
const READY: Duration =
    if cfg!(test) { Duration::from_millis(700) } else { Duration::from_secs(90) };
/// The search for lyrics waits for the answer, so it is not worth more than this once the model is
/// ready.
const ANSWER: Duration =
    if cfg!(test) { Duration::from_millis(300) } else { Duration::from_secs(15) };
/// On the CPU the model may stay loaded for the next song. On the GPU it leaves at once if no song
/// is expected.
const IDLE: Duration =
    if cfg!(test) { Duration::from_millis(600) } else { Duration::from_secs(90) };

/// How long it stays for songs that are announced but do not come, e.g. because a download hangs.
const EXPECT: Duration =
    if cfg!(test) { Duration::from_millis(1200) } else { Duration::from_secs(600) };

/// What is known about a recording.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TitleQuestion {
    pub title: String,
    pub uploader: Option<String>,
    pub file_name: Option<String>,
    pub tags: Vec<(String, String)>,
    pub description: Option<String>,
}
impl TitleQuestion {
    /// Without control characters and excess length.
    pub fn limited(&self) -> Self {
        let some =
            |s: &Option<String>, n| s.as_deref().map(|s| short(s, n)).filter(|s| !s.is_empty());
        // Links and hashtags fill descriptions without naming anything.
        let about = |d: &str| {
            d.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.contains("://") && !l.starts_with('#'))
                .take(6)
                .collect::<Vec<_>>()
                .join("\n")
        };
        Self {
            title: short(&self.title, 200),
            uploader: some(&self.uploader, 80),
            file_name: some(&self.file_name, 200),
            tags: self
                .tags
                .iter()
                .take(6)
                .map(|(k, v)| (short(k, 20), short(v, 80)))
                .filter(|t| !t.1.is_empty())
                .collect(),
            description: some(&self.description.as_deref().map(about), 300),
        }
    }
    /// Everything that a name can be copied from.
    pub fn texts(&self) -> Vec<&str> {
        std::iter::once(self.title.as_str())
            .chain(self.uploader.as_deref())
            .chain(self.file_name.as_deref())
            .chain(self.tags.iter().map(|t| t.1.as_str()))
            .chain(self.description.as_deref())
            .collect()
    }
    fn json(&self) -> String {
        let mut m = serde_json::Map::new();
        m.insert("title".into(), self.title.clone().into());
        // Always present in the examples too.
        m.insert("uploader".into(), self.uploader.clone().unwrap_or_default().into());
        if let Some(f) = &self.file_name {
            m.insert("file".into(), f.clone().into());
        }
        if !self.tags.is_empty() {
            m.insert(
                "tags".into(),
                self.tags.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().into(),
            );
        }
        if let Some(d) = &self.description {
            m.insert("description".into(), d.clone().into());
        }
        Value::Object(m).to_string()
    }
}
fn short(s: &str, n: usize) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(n)
        .collect::<String>()
        .trim()
        .to_string()
}

/// Every name and every word of a query occurs in the question, in the question's spelling.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TitleAnswer {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub queries: Vec<String>,
}

const SYSTEM: &str = r#"You read the metadata of a music video or audio file and name the song in it.
Return JSON:
- title: the song title only, in its original language and script. Leave out translations, "Full", "MV", "Official", lyrics or subtitle notes, quality, version, track numbers, and the film, anime or album it belongs to.
- artist: the original performer named in the text. For a cover, the original performer, not the person covering it. null if the text does not name one. The uploader is often not the artist; use it only if it clearly is.
- queries: 2 to 4 short search phrases for lyric sites, best first: "title artist", then the title alone, then other spellings that appear in the text.
Copy names exactly as written. Never invent a name."#;

/// Title, uploader, song, artist, queries. All invented.
type Example =
    (&'static str, &'static str, &'static str, Option<&'static str>, &'static [&'static str]);
const EXAMPLES: &[Example] = &[
    (
        "【完整版】張學良測試 Mr. Test《山邊的燈》電視劇「某某」片尾曲 1080P 動態歌詞",
        "好聽音樂",
        "山邊的燈",
        Some("張學良測試"),
        &["山邊的燈 張學良測試", "山邊的燈"],
    ),
    (
        "アニメ「星の庭」OP 空色レター 水瀬テスト フル 歌詞付き",
        "アニメ曲集",
        "空色レター",
        Some("水瀬テスト"),
        &["空色レター 水瀬テスト", "空色レター"],
    ),
    ("青い鳥の歌 Full 中字", "user8841", "青い鳥の歌", None, &["青い鳥の歌"]),
    (
        "Night Bus feat. Mira - Paper Lights (Official Audio)",
        "Mira",
        "Paper Lights",
        Some("Night Bus"),
        &["Paper Lights Night Bus", "Paper Lights Mira", "Paper Lights"],
    ),
    ("02_河岸 ver2_320k", "music", "河岸", None, &["河岸"]),
];

fn body(q: &TitleQuestion) -> Value {
    body_of(q.json())
}
/// Makes the server read the part that all questions share, which takes most of the time of the
/// first one.
fn warm_up() -> Value {
    let mut b = body_of(TitleQuestion { title: "-".into(), ..Default::default() }.json());
    b["max_tokens"] = 1.into();
    b
}
fn body_of(question: String) -> Value {
    let say = |role: &str, content: String| json!({ "role": role, "content": content });
    let mut messages = vec![say("system", SYSTEM.into())];
    for (title, uploader, song, artist, queries) in EXAMPLES {
        messages.push(say(
            "user",
            TitleQuestion {
                title: (*title).into(),
                uploader: Some((*uploader).into()),
                ..Default::default()
            }
            .json(),
        ));
        // Written by hand: the order of the keys matters to the model.
        messages.push(say(
            "assistant",
            format!(
                r#"{{"title":{},"artist":{},"queries":{}}}"#,
                json!(song),
                json!(artist),
                json!(queries)
            ),
        ));
    }
    messages.push(say("user", question));
    let text = |n: u32| json!({ "type": "string", "maxLength": n });
    json!({
        "messages": messages, "temperature": 0, "max_tokens": 260, "chat_template_kwargs": { "enable_thinking": false },
        "response_format": { "type": "json_schema", "json_schema": { "name": "song", "strict": true, "schema": {
            "type": "object", "additionalProperties": false, "required": ["title", "artist", "queries"],
            "properties": { "title": text(120), "artist": { "anyOf": [text(80), { "type": "null" }] }, "queries": { "type": "array", "items": text(120), "minItems": 1, "maxItems": 4 } },
        } } },
    })
}

/// Keeps what the question itself says.
fn check(q: &TitleQuestion, reply: &Value) -> Result<TitleAnswer> {
    #[derive(Deserialize)]
    struct Said {
        title: String,
        artist: Option<String>,
        #[serde(default)]
        queries: Vec<String>,
    }
    let text = reply["choices"][0]["message"]["content"].as_str().unwrap_or_default();
    let said: Said = serde_json::from_str(text).map_err(|_| {
        MlError::ModelFailed("the title model did not answer in the agreed form".into())
    })?;
    let texts = q.texts();
    let mut queries: Vec<String> = vec![];
    for s in said.queries.iter().take(4) {
        let words: Option<Vec<String>> = short(s, 100)
            .split_whitespace()
            .map(|w| {
                ground(&texts, w)
                    .or_else(|| (!w.chars().any(char::is_alphanumeric)).then(String::new))
            })
            .collect();
        let s = short(&words.unwrap_or_default().join(" "), 100);
        if !s.is_empty() && !queries.contains(&s) {
            queries.push(s)
        }
    }
    Ok(TitleAnswer {
        title: ground(&texts, &said.title),
        artist: said.artist.and_then(|a| ground(&texts, &a)),
        queries,
    })
}

pub struct TitleReader {
    store: Arc<ModelStore>,
    gate: GpuGate,
    runtime: Arc<dyn Runtime>,
    settings: Mutex<Option<ModelSettings>>,
    live: tokio::sync::Mutex<Option<Live>>,
    waiting: AtomicUsize,
    /// Songs whose title will be read soon.
    expected: AtomicUsize,
    /// `expected` went down to zero.
    done: tokio::sync::Notify,
    /// This GPU or its driver cannot run it; no need to find out again for every song.
    no_gpu: AtomicBool,
    /// The download was started. Once per run, so that cancelling it means something.
    fetched: AtomicBool,
}

/// Keeps the model ready until it is dropped, see [`TitleReader::expect`].
pub struct Expected(Arc<TitleReader>);
impl Drop for Expected {
    fn drop(&mut self) {
        if self.0.expected.fetch_sub(1, SeqCst) == 1 {
            self.0.done.notify_one()
        }
    }
}

impl TitleReader {
    /// Must run inside a Tokio runtime.
    pub fn new(store: Arc<ModelStore>, gate: GpuGate, runtime: Arc<dyn Runtime>) -> Arc<Self> {
        let me = Arc::new(Self {
            store,
            gate,
            runtime,
            settings: Default::default(),
            live: Default::default(),
            waiting: Default::default(),
            expected: Default::default(),
            done: Default::default(),
            no_gpu: Default::default(),
            fetched: Default::default(),
        });
        let weak = Arc::downgrade(&me);
        tokio::spawn(async move {
            loop {
                let Some(me) = weak.upgrade() else { return };
                let gate = me.gate.clone();
                let done = async { me.done.notified().await };
                let wanted = tokio::select! { _ = tokio::time::sleep(IDLE / 6) => false, _ = done => false, _ = gate.wanted() => true };
                if wanted && me.make_room().await && me.expected.load(SeqCst) > 0 {
                    me.warm().await
                }
                me.rest(IDLE).await;
                drop(me);
                // Whoever waited has the GPU by now, or waits for a title that is being read.
                tokio::time::sleep(Duration::from_millis(if wanted { 100 } else { 1 })).await;
            }
        });
        me
    }
    /// `tier` must be resolved, not `Auto`.
    pub fn configure(&self, s: &ModelSettings) {
        *self.settings.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(s.clone()).filter(|s| s.read_titles && s.tier != ModelTier::Off)
    }

    fn models(&self) -> Option<(&ModelSpec, &ModelSpec)> {
        let s = self.settings.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
        let m = self.store.manifest();
        let (model, exe) = (
            m.resolve(TASK, s.tier, &s.overrides)?,
            m.resolve(RUNTIME_TASK, s.tier, &s.overrides)?,
        );
        (!model.files.is_empty() && !exe.files.is_empty()).then_some((model, exe))
    }
    /// What the current settings need.
    pub fn wanted(&self) -> Vec<String> {
        self.models().map(|(m, e)| vec![m.id.clone(), e.id.clone()]).unwrap_or_default()
    }
    pub async fn is_running(&self) -> bool {
        self.live.lock().await.is_some()
    }

    /// Loads the model for a title that comes later, so that it is ready by then. It uses the GPU
    /// only as long as nobody else wants it, and moves to the CPU then. `None` if there is no model
    /// to load.
    pub fn expect(self: &Arc<Self>) -> Option<Expected> {
        let (model, exe) = self.models()?;
        if !self.store.is_ready(&model.id) || !self.store.is_ready(&exe.id) {
            return None;
        }
        self.expected.fetch_add(1, SeqCst);
        let me = self.clone();
        tokio::spawn(async move { me.warm().await });
        Some(Expected(self.clone()))
    }
    async fn warm(&self) {
        let Some((model, exe)) = self.models() else { return };
        let mut slot = self.live.lock().await;
        if self.expected.load(SeqCst) == 0 && self.waiting.load(SeqCst) == 0 {
            return;
        }
        if let Some(l) = slot.as_mut()
            && l.server.alive()
        {
            l.used = Instant::now();
            return;
        }
        *slot = None;
        match tokio::time::timeout(READY, self.start(&mut slot, model, exe, true)).await {
            Ok(Ok(_)) => return,
            Ok(Err(e)) => {
                tracing::warn!(error = %e, "the title model could not be loaded ahead of time")
            }
            Err(_) => tracing::warn!("the title model took too long to load ahead of time"),
        }
        end(&mut slot).await;
    }
    /// Gives the GPU back unless a title is being read. False if there was nothing to give.
    async fn make_room(&self) -> bool {
        if self.waiting.load(SeqCst) > 0 {
            return false;
        }
        let mut slot = self.live.lock().await;
        if slot.as_ref().is_none_or(|l| l.gpu.is_none()) {
            return false;
        }
        end(&mut slot).await;
        true
    }

    /// Fails with `Unsupported` when switched off and `ModelMissing` when not installed yet. If the
    /// user agreed to the download and it was interrupted, it goes on in the background; the first
    /// songs do without.
    pub async fn read(&self, q: &TitleQuestion, ctx: &TaskCtx) -> Result<TitleAnswer> {
        let Some((model, exe)) = self.models() else {
            return Err(MlError::Unsupported("reading titles is off or not available here".into()));
        };
        if !self.store.is_ready(&model.id) || !self.store.is_ready(&exe.id) {
            let idle = [model, exe]
                .iter()
                .all(|m| self.store.get(&m.id).is_ok_and(|i| i.state != ModelState::Downloading));
            if idle
                && [model, exe].iter().all(|m| self.store.permitted(&m.id))
                && !self.fetched.swap(true, SeqCst)
            {
                self.store.start_download(&model.id)?
            }
            return Err(MlError::ModelMissing(model.id.clone()));
        }
        let q = q.limited();
        struct Waiting<'a>(&'a AtomicUsize);
        impl Drop for Waiting<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, SeqCst);
            }
        }
        self.waiting.fetch_add(1, SeqCst);
        let w = Waiting(&self.waiting);
        let r = tokio::select! {
            _ = ctx.cancel.cancelled() => Err(MlError::Cancelled),
            r = self.ask(model, exe, &q) => r,
        };
        drop(w);
        self.rest(Duration::MAX).await;
        r
    }

    async fn ask(
        &self,
        model: &ModelSpec,
        exe: &ModelSpec,
        q: &TitleQuestion,
    ) -> Result<TitleAnswer> {
        let body = body(q);
        let until = Instant::now() + READY;
        let late = |_| MlError::Timeout("the title model was not ready in time".into());
        let mut slot = tokio::time::timeout_at(until, self.live.lock()).await.map_err(late)?;
        loop {
            if slot.as_mut().is_some_and(|l| !l.server.alive()) {
                *slot = None
            }
            let gpu = match &*slot {
                Some(l) => l.gpu.is_some(),
                None => {
                    let r =
                        tokio::time::timeout_at(until, self.start(&mut slot, model, exe, false))
                            .await;
                    if r.is_err() {
                        end(&mut slot).await
                    }
                    r.map_err(late)??
                }
            };
            let Some(live) = slot.as_mut() else { continue };
            live.used = Instant::now();
            // Dropping the request closes its connection, which ends the work on the server.
            let Ok(reply) = tokio::time::timeout(ANSWER, live.server.chat(&body)).await else {
                return Err(MlError::Timeout(format!("no answer within {} s", ANSWER.as_secs())));
            };
            match reply.and_then(|r| check(q, &r)) {
                Ok(a) => {
                    live.used = Instant::now();
                    return Ok(a);
                }
                Err(e) => {
                    end(&mut slot).await;
                    if !gpu {
                        return Err(e);
                    }
                    tracing::warn!(error = %e, "the title model failed on the GPU, using the CPU");
                    self.no_gpu.store(true, SeqCst);
                }
            }
        }
    }

    /// Fills the empty `slot` with a server that has read the shared part. True if the model is on
    /// the GPU. With `yields` it leaves the GPU as soon as another task wants it, and goes on with
    /// the CPU.
    async fn start(
        &self,
        slot: &mut Option<Live>,
        model: &ModelSpec,
        exe: &ModelSpec,
        yields: bool,
    ) -> Result<bool> {
        let mut cpu = false;
        let program =
            self.store.file(&exe.id, &format!("llama-server{}", std::env::consts::EXE_SUFFIX))?;
        let weights = self.store.file(&model.id, &model.files[0].path)?;
        loop {
            let mut gpu = if cpu || self.no_gpu.load(SeqCst) {
                None
            } else {
                self.gate.try_acquire(model.vram_mb).await
            };
            let on = gpu.is_some();
            let t = Instant::now();
            let work = async {
                let server = self.runtime.start(&program, &weights, on).await?;
                let load = t.elapsed();
                // The GPU stays taken until the process has ended.
                slot.insert(Live { server, gpu: gpu.take(), used: Instant::now() })
                    .server
                    .chat(&warm_up())
                    .await?;
                tracing::info!(
                    gpu = on,
                    load_ms = load.as_millis() as u64,
                    warm_up_ms = (t.elapsed() - load).as_millis() as u64,
                    "title model ready"
                );
                Ok(())
            };
            let r = tokio::select! { r = work => Some(r), _ = self.gate.wanted(), if on && yields => None };
            match r {
                Some(Ok(())) => return Ok(on),
                Some(Err(e)) => {
                    end(slot).await;
                    if !on {
                        return Err(e);
                    }
                    tracing::warn!(error = %e, "the title model does not run on the GPU, using the CPU");
                    self.no_gpu.store(true, SeqCst);
                }
                None => {
                    end(slot).await;
                    cpu = true
                }
            }
        }
    }

    /// Ends the process if nobody needs it: on the GPU now, on the CPU after `idle`, later if a
    /// song is expected.
    async fn rest(&self, idle: Duration) {
        if self.waiting.load(SeqCst) > 0 {
            return;
        }
        let mut slot = self.live.lock().await;
        let expected = self.expected.load(SeqCst) > 0;
        let over = |l: &Live| {
            if expected {
                l.used.elapsed() >= EXPECT
            } else {
                l.gpu.is_some() || l.used.elapsed() >= idle
            }
        };
        if self.waiting.load(SeqCst) > 0 || !slot.as_ref().is_some_and(over) {
            return;
        }
        end(&mut slot).await;
    }
    /// Ends the process now.
    pub async fn shutdown(&self) {
        end(&mut *self.live.lock().await).await
    }
}
/// The GPU is passed on when `gpu` drops, after the process has ended.
async fn end(slot: &mut Option<Live>) {
    if let Some(Live { server, gpu, .. }) = slot.take() {
        server.stop().await;
        drop(gpu)
    }
}

#[cfg(test)]
mod tests;
