//! `MlEngine` on top of the Python worker.

use super::{
    env::{Accelerator, PYTHON_ENV, PythonLauncher, WorkerEnv, WorkerPaths},
    supervisor::{Launcher, Supervisor, SupervisorConfig},
};
use crate::{
    engine::*,
    error::{MlError, Result},
    gate::GpuGate,
    heard::{HeardSegment, HeardToken},
    models::{ModelSpec, ModelStore, lang_task},
    tools::ToolProvider,
};
use async_trait::async_trait;
use kara_core::{F0Track, Lang, ModelSettings, ModelTier, NeededItem, Note, Part, StemKind};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

pub struct WorkerEngine {
    env: Arc<WorkerEnv>,
    sup: Arc<Supervisor>,
    store: Arc<ModelStore>,
    gate: GpuGate,
    settings: Mutex<ModelSettings>,
    /// Model family in VRAM and its size, as long as the process runs.
    resident: Mutex<Option<(String, u32)>>,
    /// Methods under which the worker died or hung on the GPU of a Mac.
    off_gpu: Mutex<BTreeSet<String>>,
}

impl WorkerEngine {
    /// `settings.tier` must already be resolved, not `Auto`.
    pub fn new(
        paths: WorkerPaths,
        tools: Arc<dyn ToolProvider>,
        accel: Accelerator,
        store: Arc<ModelStore>,
        gate: GpuGate,
        settings: ModelSettings,
    ) -> Self {
        let env = Arc::new(WorkerEnv::new(paths, tools, accel));
        let launcher = Arc::new(PythonLauncher(env.clone()));
        Self::with_launcher(env, launcher, SupervisorConfig::default(), store, gate, settings)
    }
    pub fn with_launcher(
        env: Arc<WorkerEnv>,
        launcher: Arc<dyn Launcher>,
        cfg: SupervisorConfig,
        store: Arc<ModelStore>,
        gate: GpuGate,
        settings: ModelSettings,
    ) -> Self {
        Self {
            env,
            sup: Supervisor::new(launcher, cfg),
            store,
            gate,
            settings: Mutex::new(settings),
            resident: Default::default(),
            off_gpu: Default::default(),
        }
    }
    pub fn env(&self) -> &WorkerEnv {
        &self.env
    }
    pub fn configure(&self, s: ModelSettings) {
        *self.settings.lock().unwrap_or_else(|e| e.into_inner()) = s
    }
    pub fn is_running(&self) -> bool {
        self.sup.is_running()
    }
    pub async fn shutdown(&self) {
        self.sup.shutdown().await;
        self.set_resident(None)
    }

    fn set_resident(&self, r: Option<(String, u32)>) {
        *self.resident.lock().unwrap_or_else(|e| e.into_inner()) = r
    }
    fn model(&self, task: &str) -> Option<ModelSpec> {
        let s = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        // Switched off by the user, which is not a missing capability.
        if task == "separation.karaoke" && !s.split_backing {
            return None;
        }
        self.store.manifest().resolve(task, s.tier, &s.overrides).cloned()
    }
    /// The models that `w` cannot do without, by task. `None`: this tier has none for it.
    fn wanted(&self, w: Work) -> Option<Vec<(String, ModelSpec)>> {
        let one = |t: &str| Some((t.to_string(), self.model(t)?));
        match w {
            Work::Separate => Some(vec![one("separation")?]),
            Work::Melody => Some(vec![one("f0")?, one("notes")?]),
            Work::DetectLanguage => Some(vec![("lid".into(), self.lid()?.0)]),
            Work::Transcribe(l) => Some(vec![(lang_task("asr", l), self.for_lang("asr", l)?)]),
            Work::Align(l) => Some(vec![(lang_task("align", l), self.for_lang("align", l)?)]),
        }
    }
    /// The same for a task that starts now, all installed. Nothing is downloaded here: see
    /// [`MlEngine::needs`].
    fn ready(&self, w: Work, ctx: &TaskCtx) -> Result<Vec<ModelSpec>> {
        self.wanted(w)
            .ok_or_else(|| MlError::ModelMissing(format!("no model for {w:?}")))?
            .into_iter()
            .map(|(task, m)| {
                if self.store.is_ready(&m.id) {
                    return Ok(m);
                }
                ctx.installed_only
                    .then(|| self.instead(&task))
                    .flatten()
                    .ok_or(MlError::ModelMissing(m.id))
            })
            .collect()
    }
    fn instead(&self, task: &str) -> Option<ModelSpec> {
        let s = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        self.store.manifest().substitute(task, &s, &|id| self.store.is_ready(id)).cloned()
    }
    /// A model that only improves the result.
    fn optional(&self, task: &str) -> Option<ModelSpec> {
        self.model(task).filter(|m| self.store.is_ready(&m.id))
    }
    /// A model that would be of use here if it were installed.
    fn to_offer(&self, task: &str) -> Option<String> {
        self.model(task)
            .filter(|m| {
                self.env.accelerator() != Accelerator::Cpu
                    && !m.files.is_empty()
                    && !self.store.is_ready(&m.id)
            })
            .map(|m| m.id)
    }

    /// See [`crate::models::Manifest::for_lang`].
    fn for_lang(&self, task: &str, lang: Lang) -> Option<ModelSpec> {
        let s = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        self.store.manifest().for_lang(task, lang, &s, &|id| self.store.is_ready(id)).cloned()
    }

    /// The model that tells the language, and how much it is worth. One made for this is used
    /// whenever it is there, see [`crate::models::Manifest::lid_model`] for when it is wanted.
    fn lid(&self) -> Option<(ModelSpec, Quality)> {
        let s = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        let own = self
            .store
            .manifest()
            .resolve("lid", s.tier, &s.overrides)
            .filter(|m| m.only_lid() && self.store.is_ready(&m.id));
        let m = own
            .or_else(|| self.store.manifest().lid_model(&s))
            .or_else(|| self.store.manifest().substitute("lid", &s, &|id| self.store.is_ready(id)))?
            .clone();
        let q = if m.only_lid() { Quality::High } else { Quality::Basic };
        Some((m, q))
    }

    /// Models the current settings use for a song in `lang`, so that they can be fetched ahead of
    /// time.
    pub fn models_for(&self, lang: Lang) -> Vec<String> {
        let tasks = ["separation", "separation.karaoke", "f0", "notes", "beats"];
        let mut ids = Vec::new();
        for id in tasks
            .iter()
            .filter_map(|t| self.model(t))
            .chain(self.lid().map(|l| l.0))
            .chain(self.for_lang("asr", lang))
            .map(|m| m.id)
            .chain(self.timing_models(lang))
        {
            if !ids.contains(&id) {
                ids.push(id)
            }
        }
        ids
    }
    /// Voice detection and all aligners for a language. The worker uses those that are installed.
    fn timing_models(&self, lang: Lang) -> Vec<String> {
        let s = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        let m = self.store.manifest();
        m.resolve("vad", s.tier, &s.overrides)
            .map(|m| m.id.clone())
            .into_iter()
            .chain(m.aligners(&lang_task("align", lang), s.tier, &s.overrides))
            .collect()
    }

    /// Notes when the environment has to be installed again, which the next song then asks for.
    async fn call(&self, method: &str, params: Value, ctx: &TaskCtx) -> Result<Value> {
        let r = self.sup.call(method, params, ctx).await;
        if let Err(MlError::Environment(why)) = &r {
            self.env.mark_broken(why);
        }
        r
    }
    /// Prepares a new installation of the Python environment; [`WorkerEnv::ensure`] then does it.
    /// False while a song is being worked on or the environment is being installed.
    pub async fn begin_repair(&self) -> Result<bool> {
        if self.sup.is_busy() || self.env.is_installing() {
            return Ok(false);
        }
        self.env.request_repair()?;
        self.shutdown().await;
        Ok(true)
    }

    async fn run(
        &self,
        method: &str,
        mut params: Value,
        models: &[&ModelSpec],
        ctx: &TaskCtx,
    ) -> Result<Value> {
        if !self.env.is_ready() {
            return Err(MlError::ModelMissing(PYTHON_ENV.into()));
        }
        self.env.ensure(ctx).await?;
        for m in models {
            self.store.installed(&m.id)?;
        }
        let heaviest = models.iter().max_by_key(|m| m.vram_mb);
        let (family, vram) = heaviest.map(|m| (m.family.clone(), m.vram_mb)).unwrap_or_default();
        if vram == 0 || self.env.accelerator() == Accelerator::Cpu {
            return self.call(method, params, ctx).await;
        }
        if self.env.accelerator() == Accelerator::Mps {
            // Memory is not waited for: it is that of the whole computer, macOS makes room by
            // itself, and the worker goes to the processor when there is not enough.
            let _turn = self.gate.turn(ctx).await?;
            return self.on_mac(method, params, ctx).await;
        }

        let start = models.iter().map(|m| m.vram_to_start()).max().unwrap_or(0);
        let smaller = {
            let s = self.settings.lock().unwrap_or_else(|e| e.into_inner());
            self.store.manifest().smaller(models, &s)
        };
        const OOM_RETRIES: u32 = 2;
        let mut attempt = 0;
        loop {
            // First the turn: another task may still be working with the model that is loaded.
            let mut turn = self.gate.turn(ctx).await?;
            turn.smaller = smaller;
            let mut own = if self.sup.is_running() {
                self.resident.lock().unwrap_or_else(|e| e.into_inner()).clone()
            } else {
                None
            };
            if own.as_ref().is_some_and(|(f, _)| *f != family) {
                // Free the old family first so that the measurement is exact.
                self.unload().await?;
                own = None;
            }
            // A model that is not loaded yet also has to leave room for other programs, or the
            // worker refuses.
            let reserve = if own.is_none() { reserve_mb() } else { 0 };
            let _gpu = turn.room(start + reserve, own.map_or(0, |(_, mb)| mb), ctx).await?;
            // The user said how much is enough: the worker then does not refuse either.
            if let Some(p) = params.as_object_mut() {
                p.insert("force_vram".into(), self.gate.config().start_mb.is_some().into());
            }
            let r = self.call(method, params.clone(), ctx).await;
            if self.sup.is_running() {
                self.set_resident(Some((family.clone(), vram)))
            }
            match r {
                // The worker already tried smaller chunks. Another program took the memory: release
                // ours and queue again.
                Err(MlError::OutOfMemory(e))
                    if attempt < OOM_RETRIES && self.gate.config().wait =>
                {
                    attempt += 1;
                    tracing::warn!(method, attempt, error = %e, "out of VRAM, waiting to retry");
                    self.unload().await?;
                    drop(_gpu);
                    let pause = self.gate.config().poll;
                    tokio::select! { _ = ctx.cancel.cancelled() => return Err(MlError::Cancelled), _ = tokio::time::sleep(pause) => {} }
                }
                r => return r,
            }
        }
    }
}

impl WorkerEngine {
    /// The worker itself repeats on the processor what fails on the GPU of a Mac. Metal can also
    /// end the process or never answer, and then it cannot.
    async fn on_mac(&self, method: &str, mut params: Value, ctx: &TaskCtx) -> Result<Value> {
        let known = || self.off_gpu.lock().unwrap_or_else(|e| e.into_inner());
        if !known().contains(method) {
            match self.call(method, params.clone(), ctx).await {
                Err(e @ (MlError::Worker(_) | MlError::Timeout(_))) => {
                    tracing::warn!(method, error = %e, "failed on the Apple GPU, using the CPU")
                }
                r => return r,
            }
        }
        if let Some(p) = params.as_object_mut() {
            p.insert("device".into(), "cpu".into());
        }
        let r = self.call(method, params, ctx).await;
        if r.is_ok() {
            known().insert(method.into());
        }
        r
    }
}

/// `RESERVE_MB` in runtime.py.
fn reserve_mb() -> u32 {
    std::env::var("KARAOKE_VRAM_RESERVE_MB")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|v| *v > 0)
        .unwrap_or(768)
}
fn path(p: &Path) -> String {
    p.display().to_string()
}
fn lang_code(l: Lang) -> Option<Value> {
    if matches!(l, Lang::Unknown | Lang::Other) { None } else { serde_json::to_value(l).ok() }
}
/// Accepts our codes and common ISO variants.
fn parse_lang(s: &str) -> Lang {
    match s.to_lowercase().split(['-', '_']).next().unwrap_or("") {
        "zh" | "cmn" | "chinese" | "mandarin" => Lang::Zh,
        "yue" | "cantonese" => Lang::Yue,
        "nan" | "minnan" => Lang::Nan,
        "ja" | "jpn" | "japanese" => Lang::Ja,
        "en" | "eng" | "english" => Lang::En,
        "ko" | "kor" | "korean" => Lang::Ko,
        "" | "unknown" | "none" => Lang::Unknown,
        _ => Lang::Other,
    }
}
fn ms(v: f64) -> u32 {
    if v.is_finite() { v.round().clamp(0.0, u32::MAX as f64) as u32 } else { 0 }
}
fn parse<T: for<'a> Deserialize<'a>>(method: &str, v: Value) -> Result<T> {
    serde_json::from_value(v)
        .map_err(|e| MlError::Worker(format!("{method}: unexpected result: {e}")))
}

#[derive(Deserialize)]
struct WireToken {
    #[serde(default)]
    text: String,
    start_ms: f64,
    end_ms: f64,
    #[serde(default)]
    confidence: Option<f32>,
}
#[derive(Deserialize)]
struct WireSegment {
    start_ms: f64,
    end_ms: f64,
    text: String,
    #[serde(default)]
    tokens: Vec<WireToken>,
    #[serde(default)]
    lang: Option<String>,
}
#[derive(Deserialize)]
struct WireTranscript {
    #[serde(default)]
    lang: Option<String>,
    segments: Vec<WireSegment>,
}
#[derive(Deserialize)]
struct WireAligned {
    id: String,
    tokens: Vec<WireToken>,
    #[serde(default)]
    fits: Option<[f32; 2]>,
}
#[derive(Deserialize)]
struct WireAlignment {
    lines: Vec<WireAligned>,
}
#[derive(Deserialize)]
struct WireF0 {
    hop_ms: f32,
    cents: Vec<Option<f64>>,
    #[serde(default)]
    rms_db: Vec<Option<f64>>,
}
#[derive(Deserialize)]
struct WireNote {
    start_ms: f64,
    end_ms: f64,
    midi: f32,
    #[serde(default)]
    confidence: Option<f32>,
}
#[derive(Deserialize)]
struct WireMelody {
    f0: WireF0,
    #[serde(default)]
    notes: Vec<WireNote>,
    #[serde(default)]
    bpm: Option<f32>,
    #[serde(default)]
    beats_ms: Option<Vec<f64>>,
    #[serde(default)]
    downbeats_ms: Option<Vec<f64>>,
    #[serde(default)]
    talk_ms: Option<Vec<(f64, f64)>>,
}
#[derive(Deserialize)]
struct WireSeparated {
    files: std::collections::BTreeMap<String, Option<PathBuf>>,
    #[serde(default)]
    no_lead: bool,
}
#[derive(Deserialize)]
struct WireLang {
    lang: String,
    #[serde(default)]
    confidence: f32,
}

fn many<const N: usize>(v: Vec<ModelSpec>) -> Result<[ModelSpec; N]> {
    v.try_into().map_err(|_| MlError::Internal("wrong number of models".into()))
}
fn conf(c: Option<f32>, default: f32) -> f32 {
    c.filter(|c| c.is_finite()).unwrap_or(default).clamp(0.0, 1.0)
}

#[async_trait]
impl MlEngine for WorkerEngine {
    fn name(&self) -> &'static str {
        "worker"
    }

    async fn capabilities(&self) -> Capabilities {
        let mut notes = vec![];
        if let Err(e) = self.env.availability() {
            return Capabilities { notes: vec![e.to_string()], ..Default::default() };
        }
        let mut q = |task: &str| {
            if self.model(task).is_some() {
                Quality::High
            } else {
                notes.push(format!("no model for {task}"));
                Quality::None
            }
        };
        let (separate, transcribe, align, melody, detect_language) = (
            q("separation"),
            q("asr.other"),
            q("align.other"),
            q("f0").min(q("notes")),
            self.lid().map_or(Quality::None, |l| l.1),
        );
        let languages = self.settings.lock().unwrap_or_else(|e| e.into_inner()).languages.clone();
        Capabilities {
            separate,
            split_backing: self.model("separation.karaoke").is_some(),
            transcribe,
            align,
            melody,
            detect_language,
            languages,
            notes,
        }
    }

    async fn needs(&self, w: Work) -> Needs {
        let Some(main) = self.wanted(w) else { return Needs::default() };
        let ready = |id: &str| self.store.is_ready(id);
        let python = self.env.is_ready();
        let extra: Vec<String> = match w {
            Work::Separate => self.model("separation.karaoke").map(|m| m.id).into_iter().collect(),
            Work::Melody => self.model("beats").map(|m| m.id).into_iter().collect(),
            Work::Transcribe(l) | Work::Align(l) => self.timing_models(l),
            Work::DetectLanguage => vec![],
        };
        let substitute =
            python && main.iter().all(|(t, m)| ready(&m.id) || self.instead(t).is_some());
        let mut missing: Vec<NeededItem> =
            main.iter().filter(|(_, m)| !ready(&m.id)).map(|(_, m)| self.store.needed(m)).collect();
        if !python {
            missing.push(self.env.item())
        }
        let extra = extra
            .iter()
            .filter(|id| !ready(id) && !main.iter().any(|(_, m)| m.id == **id))
            .filter_map(|id| self.store.spec(id).ok())
            .filter(|m| !m.files.is_empty())
            .map(|m| self.store.needed(m))
            .collect();
        Needs { missing, extra, substitute }
    }

    async fn separate(&self, req: SeparateRequest, ctx: &TaskCtx) -> Result<SeparateOutput> {
        let [sep] = many(self.ready(Work::Separate, ctx)?)?;
        let kar = self.optional("separation.karaoke");
        let mut p = json!({ "input": path(&req.input), "out_dir": path(&req.out_dir), "model": sep.id, "stems": ["instrumental", "vocals", "lead", "backing"] });
        if let Some(k) = &kar {
            p["karaoke_model"] = k.id.clone().into()
        }
        let models: Vec<_> = std::iter::once(&sep).chain(&kar).collect();
        let w: WireSeparated = parse("separate", self.run("separate", p, &models, ctx).await?)?;
        let mut out = SeparateOutput { quality: Quality::High, ..Default::default() };
        for k in [StemKind::Instrumental, StemKind::Vocals, StemKind::Lead, StemKind::Backing] {
            if let Some(Some(f)) = w.files.get(k.key()) {
                let f = if f.is_absolute() { f.clone() } else { req.out_dir.join(f) };
                if !f.is_file() {
                    return Err(MlError::Worker(format!(
                        "separate: {} was reported but not written",
                        k.key()
                    )));
                }
                out.files.insert(k.key(), f);
            }
        }
        if w.no_lead
            && let Some(v) = out.get(StemKind::Vocals).cloned()
        {
            // The model could not tell lead from backing, which happens with choirs and with some
            // solo singers. The worker then wrote a copy of the vocals and a silent file.
            for k in [StemKind::Lead, StemKind::Backing] {
                if let Some(f) = out.files.remove(k.key())
                    && f != v
                {
                    let _ = std::fs::remove_file(f);
                }
            }
        }
        if out.get(StemKind::Instrumental).is_none() {
            return Err(MlError::Worker("separate: no instrumental".into()));
        }
        if out.get(StemKind::Lead).is_none() {
            let v = out
                .get(StemKind::Vocals)
                .cloned()
                .ok_or_else(|| MlError::Worker("separate: no vocals".into()))?;
            out.files.insert(StemKind::Lead.key(), v);
        }
        Ok(out)
    }

    fn duet_model(&self) -> Option<String> {
        self.to_offer("separation.voices")
    }
    fn pair_model(&self) -> Option<String> {
        self.to_offer("separation.duet")
    }
    async fn split_voices(&self, req: VoicesRequest, ctx: &TaskCtx) -> Result<Option<Voices>> {
        #[derive(Deserialize)]
        struct Wire {
            files: Option<WireVoices>,
        }
        #[derive(Deserialize)]
        struct WireVoices {
            male: PathBuf,
            female: PathBuf,
        }
        // Longer than the song itself on a processor, for something that most songs do not need.
        if self.env.accelerator() == Accelerator::Cpu {
            return Err(MlError::Unsupported("splitting duets without a graphics card".into()));
        }
        let m = self
            .optional("separation.voices")
            .ok_or_else(|| MlError::ModelMissing("separation.voices".into()))?;
        let p = json!({ "input": path(&req.input), "out_dir": path(&req.out_dir), "model": m.id, "expected": req.expected });
        let w: Wire = parse("split_voices", self.run("split_voices", p, &[&m], ctx).await?)?;
        let Some(f) = w.files else { return Ok(None) };
        // `join` leaves absolute paths as they are.
        let v = Voices { male: req.out_dir.join(f.male), female: req.out_dir.join(f.female) };
        if !v.male.is_file() || !v.female.is_file() {
            return Err(MlError::Worker("split_voices: a stem was not written".into()));
        }
        Ok(Some(v))
    }
    async fn split_pair(&self, req: PairRequest, ctx: &TaskCtx) -> Result<Option<Pair>> {
        #[derive(Deserialize)]
        struct Wire {
            files: Option<WirePair>,
            #[serde(default)]
            breaks: Vec<f64>,
        }
        #[derive(Deserialize)]
        struct WirePair {
            #[serde(rename = "1")]
            one: PathBuf,
            #[serde(rename = "2")]
            two: PathBuf,
        }
        if self.env.accelerator() == Accelerator::Cpu {
            return Err(MlError::Unsupported("splitting duets without a graphics card".into()));
        }
        let m = self
            .optional("separation.duet")
            .ok_or_else(|| MlError::ModelMissing("separation.duet".into()))?;
        let p = json!({ "input": path(&req.input), "lead": path(&req.lead), "out_dir": path(&req.out_dir), "model": m.id, "spots": req.spots, "expected": req.expected });
        let w: Wire = parse("split_duet", self.run("split_duet", p, &[&m], ctx).await?)?;
        let Some(f) = w.files else { return Ok(None) };
        let voices = [req.out_dir.join(f.one), req.out_dir.join(f.two)];
        if !voices.iter().all(|v| v.is_file()) {
            return Err(MlError::Worker("split_duet: a voice was not written".into()));
        }
        Ok(Some(Pair { voices, breaks: w.breaks.into_iter().map(ms).collect() }))
    }

    async fn transcribe(&self, req: TranscribeRequest, ctx: &TaskCtx) -> Result<Transcript> {
        let [m] = many(self.ready(Work::Transcribe(req.lang), ctx)?)?;
        let mut p = json!({ "input": path(&req.input), "model": m.id });
        if let Some(l) = lang_code(req.lang) {
            p["lang"] = l
        }
        let w: WireTranscript = parse("transcribe", self.run("transcribe", p, &[&m], ctx).await?)?;
        let lang = w.lang.as_deref().map_or(req.lang, parse_lang);
        let segments = w
            .segments
            .into_iter()
            .map(|s| HeardSegment {
                start_ms: ms(s.start_ms),
                end_ms: ms(s.end_ms),
                text: s.text,
                lang: s.lang.as_deref().map_or(lang, parse_lang),
                tokens: s
                    .tokens
                    .into_iter()
                    .map(|t| HeardToken {
                        text: t.text,
                        start_ms: ms(t.start_ms),
                        end_ms: ms(t.end_ms),
                        confidence: conf(t.confidence, 0.5),
                    })
                    .collect(),
            })
            .collect();
        Ok(Transcript { lang, segments, quality: Quality::High })
    }

    async fn align(&self, req: AlignRequest, ctx: &TaskCtx) -> Result<Alignment> {
        let [m] = many(self.ready(Work::Align(req.lang), ctx)?)?;
        let mut p = json!({ "input": path(&req.input), "model": m.id, "lines": req.lines });
        if !req.voices.is_empty() {
            p["voices"] = req
                .voices
                .iter()
                .map(|(k, v)| (k.clone(), Value::from(path(v))))
                .collect::<serde_json::Map<_, _>>()
                .into()
        }
        if let Some(v) = &req.pair {
            p["pair"] = v.iter().map(|f| Value::from(path(f))).collect()
        }
        p["lang"] = lang_code(req.lang).unwrap_or_else(|| "other".into());
        let w: WireAlignment = parse("align", self.run("align", p, &[&m], ctx).await?)?;
        let lines = w
            .lines
            .into_iter()
            .map(|l| AlignedLine {
                id: l.id,
                tokens: l
                    .tokens
                    .into_iter()
                    .map(|t| AlignedToken {
                        start_ms: ms(t.start_ms),
                        end_ms: ms(t.end_ms),
                        confidence: conf(t.confidence, 0.5),
                    })
                    .collect(),
                fits: l.fits,
            })
            .collect();
        Ok(Alignment { lines, quality: Quality::High })
    }

    async fn score_readings(
        &self,
        req: ReadingsRequest,
        ctx: &TaskCtx,
    ) -> Result<Vec<ReadingScores>> {
        #[derive(Deserialize)]
        struct Wire {
            models: Vec<ReadingScores>,
        }
        let [m] = many(self.ready(Work::Align(req.lang), ctx)?)?;
        let mut p = json!({ "input": path(&req.input), "model": m.id, "lines": req.lines, "choices": req.choices });
        p["lang"] = lang_code(req.lang).unwrap_or_else(|| "other".into());
        Ok(parse::<Wire>("score_readings", self.run("score_readings", p, &[&m], ctx).await?)?
            .models)
    }

    async fn melody(&self, req: MelodyRequest, ctx: &TaskCtx) -> Result<Melody> {
        let [f0, notes] = many(self.ready(Work::Melody, ctx)?)?;
        let beats = self.optional("beats").filter(|_| !req.notes_only);
        let mut p = json!({ "input": path(&req.input), "f0_model": f0.id, "note_model": notes.id });
        if req.notes_only {
            p["beat_model"] = "none".into()
        }
        if let Some(b) = req.bpm {
            p["bpm"] = b.into()
        }
        if let Some(b) = &beats {
            p["beat_model"] = b.id.clone().into()
        }
        if let Some(m) = &req.mix {
            p["mix"] = path(m).into()
        }
        let models: Vec<_> = [&f0, &notes].into_iter().chain(&beats).collect();
        let w: WireMelody = parse("melody", self.run("melody", p, &models, ctx).await?)?;
        if !(w.f0.hop_ms.is_finite() && w.f0.hop_ms > 0.0) {
            return Err(MlError::Worker("melody: invalid hop".into()));
        }
        let num = |v: Option<f64>| v.filter(|v| v.is_finite()).unwrap_or(0.0).round();
        let cents: Vec<u16> =
            w.f0.cents.into_iter().map(|c| num(c).clamp(0.0, 12800.0) as u16).collect();
        let mut rms_db: Vec<i8> =
            w.f0.rms_db.into_iter().map(|c| num(c).clamp(-120.0, 0.0) as i8).collect();
        rms_db.resize(cents.len(), -120);
        let notes = w
            .notes
            .into_iter()
            .filter(|n| n.midi.is_finite() && n.end_ms > n.start_ms)
            .map(|n| Note {
                start_ms: ms(n.start_ms),
                end_ms: ms(n.end_ms),
                midi: n.midi,
                part: Part::A,
                line: None,
                token: None,
                confidence: conf(n.confidence, 0.8),
            })
            .collect();
        let talk = w
            .talk_ms
            .map(|t| t.into_iter().map(|(a, b)| (ms(a), ms(b))).filter(|t| t.1 > t.0).collect());
        Ok(Melody {
            f0: F0Track { hop_ms: w.f0.hop_ms, cents, rms_db },
            notes,
            bpm: w.bpm.filter(|b| b.is_finite() && *b > 0.0),
            beats_ms: w.beats_ms.unwrap_or_default().into_iter().map(ms).collect(),
            downbeats_ms: w.downbeats_ms.unwrap_or_default().into_iter().map(ms).collect(),
            talk,
            quality: Quality::High,
        })
    }

    async fn detect_language(&self, input: PathBuf, ctx: &TaskCtx) -> Result<(Lang, f32)> {
        let [m] = many(self.ready(Work::DetectLanguage, ctx)?)?;
        let w: WireLang = parse(
            "detect_language",
            self.run(
                "detect_language",
                json!({ "input": path(&input), "model": m.id }),
                &[&m],
                ctx,
            )
            .await?,
        )?;
        Ok((parse_lang(&w.lang), conf(Some(w.confidence), 0.0)))
    }

    async fn unload(&self) -> Result<()> {
        if self.sup.is_running() {
            let ctx = TaskCtx::detached();
            // A worker that cannot even unload is stuck; ending the process frees the memory as
            // well.
            if !matches!(
                tokio::time::timeout(
                    Duration::from_secs(30),
                    self.sup.call("unload", json!({}), &ctx)
                )
                .await,
                Ok(Ok(_))
            ) {
                self.sup.shutdown().await
            }
        }
        self.set_resident(None);
        Ok(())
    }
}

/// The default accelerator for this machine.
pub fn accelerator_for(gpus: &[kara_core::GpuInfo], tier: ModelTier) -> Accelerator {
    if tier == ModelTier::Light {
        Accelerator::Cpu
    } else if gpus.iter().any(|g| g.cuda) {
        Accelerator::Cuda
    } else if gpus.iter().any(|g| g.mps) {
        Accelerator::Mps
    } else {
        Accelerator::Cpu
    }
}
