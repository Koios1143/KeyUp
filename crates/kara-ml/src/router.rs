//! Picks an engine per task from the configured tier, and falls back when one cannot do it.

use crate::{
    engine::*,
    error::{MlError, Result},
    gate::{GateConfig, GpuGate},
    models::ModelStore,
    titles::{LlamaRuntime, TitleAnswer, TitleQuestion, TitleReader},
    tools::ToolProvider,
    worker::{PYTHON_ENV, WorkerEngine, WorkerPaths, accelerator_for},
};
use async_trait::async_trait;
use kara_core::{HardwareInfo, Lang, ModelSettings, ModelTier};
use std::{
    path::PathBuf,
    sync::{Arc, RwLock},
};

struct Choice {
    tier: ModelTier,
    order: Vec<Arc<dyn MlEngine>>,
    worker: Option<Arc<WorkerEngine>>,
}

/// The engine that the rest of the system uses. Create it inside a Tokio runtime.
///
/// - `Max`, `Standard`: Python worker, then native.
/// - `Light`: native, then the Python worker on the CPU, but only if it is already installed.
/// - `Off`: every task returns [`MlError::Unsupported`].
pub struct Router {
    store: Arc<ModelStore>,
    gate: GpuGate,
    tools: Arc<dyn ToolProvider>,
    paths: WorkerPaths,
    hw: HardwareInfo,
    native: Option<Arc<dyn MlEngine>>,
    now: RwLock<Arc<Choice>>,
    titles: Option<Arc<TitleReader>>,
}

impl Router {
    /// `native` is usually a [`crate::native::NativeEngine`]; `None` when built without that
    /// feature.
    pub fn new(
        settings: &ModelSettings,
        hw: HardwareInfo,
        paths: WorkerPaths,
        store: Arc<ModelStore>,
        gate: GpuGate,
        tools: Arc<dyn ToolProvider>,
        native: Option<Arc<dyn MlEngine>>,
    ) -> Self {
        let titles = Some(TitleReader::new(store.clone(), gate.clone(), Arc::new(LlamaRuntime)));
        let r = Self {
            titles,
            store,
            gate,
            tools,
            paths,
            hw,
            native,
            now: RwLock::new(Arc::new(Choice {
                tier: ModelTier::Off,
                order: vec![],
                worker: None,
            })),
        };
        r.configure(settings);
        r
    }
    /// For tests and custom set-ups: engines in order of preference.
    pub fn fixed(order: Vec<Arc<dyn MlEngine>>, store: Arc<ModelStore>) -> Self {
        let hw = HardwareInfo {
            os: String::new(),
            cpu: String::new(),
            cores: 0,
            threads: 0,
            ram_mb: 0,
            gpus: vec![],
            disk_free_gb: 0.0,
            recommended_tier: ModelTier::Off,
        };
        Self {
            titles: None,
            store,
            gate: GpuGate::new(GateConfig::default()),
            tools: Arc::new(crate::StaticTools::default()),
            paths: WorkerPaths::new("", ""),
            hw,
            native: None,
            now: RwLock::new(Arc::new(Choice { tier: ModelTier::Max, order, worker: None })),
        }
    }

    /// Applies changed settings. Running tasks finish on the engine they started on.
    pub fn configure(&self, s: &ModelSettings) {
        self.store.set_mirror(s.mirror.clone());
        self.gate.configure(GateConfig {
            start_mb: s.start_vram_mb,
            wait: s.wait_for_vram,
            ..self.gate.config()
        });
        let tier = if s.tier == ModelTier::Auto { self.hw.recommended_tier } else { s.tier };
        let old = self.current();
        let settings = ModelSettings { tier, ..s.clone() };
        if let Some(t) = &self.titles {
            t.configure(&settings)
        }
        let native = self.native.clone();
        if let Some(n) = &native {
            n.configure(&settings)
        }
        let (order, worker): (Vec<Arc<dyn MlEngine>>, _) = match tier {
            ModelTier::Off => (vec![], None),
            _ if old.tier == tier && old.worker.is_some() => {
                if let Some(w) = &old.worker {
                    w.configure(settings)
                }
                return;
            }
            _ => {
                let accel = accelerator_for(&self.hw.gpus, tier);
                let w = Arc::new(WorkerEngine::new(
                    self.paths.clone(),
                    self.tools.clone(),
                    accel,
                    self.store.clone(),
                    self.gate.clone(),
                    settings,
                ));
                let heavy: Arc<dyn MlEngine> = w.clone();
                let order = if tier == ModelTier::Light {
                    native.into_iter().chain(w.env().is_installed().then_some(heavy)).collect()
                } else {
                    std::iter::once(heavy).chain(native).collect()
                };
                (order, Some(w))
            }
        };
        *self.now.write().unwrap_or_else(|e| e.into_inner()) =
            Arc::new(Choice { tier, order, worker });
        if let Some(w) = old.worker.clone() {
            tokio::spawn(async move { w.shutdown().await });
        }
    }

    fn current(&self) -> Arc<Choice> {
        self.now.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// Never `Auto`.
    pub fn tier(&self) -> ModelTier {
        self.current().tier
    }
    pub fn store(&self) -> &Arc<ModelStore> {
        &self.store
    }
    pub fn gate(&self) -> &GpuGate {
        &self.gate
    }
    pub fn hardware(&self) -> &HardwareInfo {
        &self.hw
    }

    /// See [`WorkerEngine::begin_repair`]. `None` when this tier runs without Python.
    pub async fn begin_repair(&self) -> Option<Result<bool>> {
        Some(self.current().worker.clone()?.begin_repair().await)
    }

    /// Models that a song in `lang` would need now, for a "download everything" button.
    pub fn wanted_models(&self, lang: Lang) -> Vec<String> {
        let c = self.current();
        let titles = self.titles.iter().flat_map(|t| t.wanted());
        let songs = match c.tier {
            ModelTier::Off => vec![],
            ModelTier::Light if self.native.is_some() => self
                .store
                .manifest()
                .models
                .iter()
                .filter(|m| m.engine() == crate::models::EngineKind::Native && !m.files.is_empty())
                .map(|m| m.id.clone())
                .collect(),
            _ => c.worker.as_ref().map(|w| w.models_for(lang)).unwrap_or_default(),
        };
        songs.into_iter().chain(titles).collect()
    }
    /// Stops the processes with models. Call before exiting.
    pub async fn shutdown(&self) {
        if let Some(t) = &self.titles {
            t.shutdown().await
        }
        let w = self.current().worker.clone();
        if let Some(w) = w {
            w.shutdown().await
        }
    }

    async fn run<T, F>(
        &self,
        task: &str,
        quality: impl Fn(&Capabilities) -> Quality,
        ctx: &TaskCtx,
        call: impl Fn(Arc<dyn MlEngine>) -> F,
    ) -> Result<T>
    where
        F: Future<Output = Result<T>>,
    {
        let c = self.current();
        let mut last = None;
        for e in &c.order {
            ctx.check()?;
            if quality(&e.capabilities().await) == Quality::None {
                continue;
            }
            match call(e.clone()).await {
                Err(err) if err.allows_fallback() => {
                    tracing::warn!(task, engine = e.name(), error = %err, "task failed, trying the next engine");
                    last.get_or_insert(err);
                }
                r => return r,
            }
        }
        // The first engine is the preferred one, so its reason matters most.
        Err(last.unwrap_or_else(|| {
            MlError::Unsupported(format!("{task} is not available on this machine"))
        }))
    }
}

#[async_trait]
impl MlEngine for Router {
    fn name(&self) -> &'static str {
        "router"
    }
    /// Of the preferred engine. Any other that is ready can stand in for it.
    async fn needs(&self, w: Work) -> Needs {
        let mut first: Option<Needs> = None;
        for e in &self.current().order {
            let c = e.capabilities().await;
            let q = match w {
                Work::Separate => c.separate,
                Work::DetectLanguage => c.detect_language,
                Work::Transcribe(_) => c.transcribe,
                Work::Align(_) => c.align,
                Work::Melody => c.melody,
            };
            if q == Quality::None {
                continue;
            }
            let n = e.needs(w).await;
            match &mut first {
                None if n.missing.is_empty() => return n,
                None => first = Some(n),
                Some(f) => f.substitute |= n.missing.is_empty() || n.substitute,
            }
        }
        first.unwrap_or_default()
    }
    fn permit(&self, ids: &[String]) {
        self.store.permit(ids)
    }
    fn permitted(&self, ids: &[String]) -> bool {
        ids.iter().all(|i| self.store.permitted(i))
    }
    /// Tools such as ffmpeg are installed by whoever uses them.
    async fn install(&self, ids: &[String], ctx: &TaskCtx) -> Result<()> {
        for id in ids {
            if id == PYTHON_ENV {
                let w = self.current().worker.clone();
                if let Some(w) = w {
                    w.env().ensure(ctx).await?
                }
            } else if self.store.manifest().get(id).is_some() {
                self.store.ensure(id, ctx).await?;
            }
        }
        Ok(())
    }
    /// The best of all engines.
    async fn capabilities(&self) -> Capabilities {
        let mut all = Capabilities::default();
        for e in &self.current().order {
            let c = e.capabilities().await;
            all = Capabilities {
                separate: all.separate.max(c.separate),
                split_backing: all.split_backing || c.split_backing,
                transcribe: all.transcribe.max(c.transcribe),
                align: all.align.max(c.align),
                melody: all.melody.max(c.melody),
                detect_language: all.detect_language.max(c.detect_language),
                languages: if all.languages.is_empty() { c.languages } else { all.languages },
                notes: all.notes.into_iter().chain(c.notes).collect(),
            };
        }
        all
    }
    async fn separate(&self, req: SeparateRequest, ctx: &TaskCtx) -> Result<SeparateOutput> {
        self.run(
            "separate",
            |c| c.separate,
            ctx,
            |e| {
                let r = req.clone();
                async move { e.separate(r, ctx).await }
            },
        )
        .await
    }
    fn duet_model(&self) -> Option<String> {
        self.current().order.iter().find_map(|e| e.duet_model())
    }
    async fn split_voices(&self, req: VoicesRequest, ctx: &TaskCtx) -> Result<Option<Voices>> {
        // Without the model there is nothing to warn about.
        for e in &self.current().order {
            match e.split_voices(req.clone(), ctx).await {
                Err(MlError::Unsupported(_) | MlError::ModelMissing(_)) => {}
                r => return r,
            }
        }
        Err(MlError::Unsupported("splitting duets".into()))
    }
    fn pair_model(&self) -> Option<String> {
        self.current().order.iter().find_map(|e| e.pair_model())
    }
    async fn split_pair(&self, req: PairRequest, ctx: &TaskCtx) -> Result<Option<Pair>> {
        for e in &self.current().order {
            match e.split_pair(req.clone(), ctx).await {
                Err(MlError::Unsupported(_) | MlError::ModelMissing(_)) => {}
                r => return r,
            }
        }
        Err(MlError::Unsupported("splitting duets".into()))
    }
    async fn transcribe(&self, req: TranscribeRequest, ctx: &TaskCtx) -> Result<Transcript> {
        self.run(
            "transcribe",
            |c| c.transcribe,
            ctx,
            |e| {
                let r = req.clone();
                async move { e.transcribe(r, ctx).await }
            },
        )
        .await
    }
    async fn align(&self, req: AlignRequest, ctx: &TaskCtx) -> Result<Alignment> {
        self.run(
            "align",
            |c| c.align,
            ctx,
            |e| {
                let r = req.clone();
                async move { e.align(r, ctx).await }
            },
        )
        .await
    }
    async fn score_readings(
        &self,
        req: ReadingsRequest,
        ctx: &TaskCtx,
    ) -> Result<Vec<ReadingScores>> {
        self.run(
            "score_readings",
            |c| c.align,
            ctx,
            |e| {
                let r = req.clone();
                async move { e.score_readings(r, ctx).await }
            },
        )
        .await
    }
    async fn melody(&self, req: MelodyRequest, ctx: &TaskCtx) -> Result<Melody> {
        self.run(
            "melody",
            |c| c.melody,
            ctx,
            |e| {
                let r = req.clone();
                async move { e.melody(r, ctx).await }
            },
        )
        .await
    }
    async fn detect_language(&self, input: PathBuf, ctx: &TaskCtx) -> Result<(Lang, f32)> {
        self.run(
            "detect_language",
            |c| c.detect_language,
            ctx,
            |e| {
                let i = input.clone();
                async move { e.detect_language(i, ctx).await }
            },
        )
        .await
    }
    fn expect_title(&self) -> Option<Box<dyn std::any::Any + Send + Sync>> {
        Some(Box::new(self.titles.as_ref()?.expect()?))
    }
    async fn read_title(&self, q: &TitleQuestion, ctx: &TaskCtx) -> Result<TitleAnswer> {
        match &self.titles {
            Some(t) => t.read(q, ctx).await,
            None => Err(MlError::Unsupported("reading titles".into())),
        }
    }
    async fn unload(&self) -> Result<()> {
        if let Some(t) = &self.titles {
            t.shutdown().await
        }
        for e in &self.current().order {
            e.unload().await?
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Manifest;

    struct Fake(&'static str, Quality, Option<MlError>);
    #[async_trait]
    impl MlEngine for Fake {
        fn name(&self) -> &'static str {
            self.0
        }
        async fn capabilities(&self) -> Capabilities {
            Capabilities { detect_language: self.1, ..Default::default() }
        }
        async fn separate(&self, _: SeparateRequest, _: &TaskCtx) -> Result<SeparateOutput> {
            Err(MlError::Unsupported("x".into()))
        }
        async fn transcribe(&self, _: TranscribeRequest, _: &TaskCtx) -> Result<Transcript> {
            Err(MlError::Unsupported("x".into()))
        }
        async fn align(&self, _: AlignRequest, _: &TaskCtx) -> Result<Alignment> {
            Err(MlError::Unsupported("x".into()))
        }
        async fn melody(&self, _: MelodyRequest, _: &TaskCtx) -> Result<Melody> {
            Err(MlError::Unsupported("x".into()))
        }
        async fn detect_language(&self, _: PathBuf, _: &TaskCtx) -> Result<(Lang, f32)> {
            match &self.2 {
                Some(e) => Err(e.clone()),
                None => Ok((if self.0 == "a" { Lang::Ja } else { Lang::Ko }, 1.0)),
            }
        }
        async fn unload(&self) -> Result<()> {
            Ok(())
        }
    }
    async fn ask(list: Vec<Fake>) -> Result<Lang> {
        let r = Router::fixed(
            list.into_iter().map(|f| Arc::new(f) as Arc<dyn MlEngine>).collect(),
            ModelStore::with_manifest("x", Manifest::default()),
        );
        r.detect_language("x".into(), &TaskCtx::detached()).await.map(|r| r.0)
    }
    #[tokio::test]
    async fn falls_back_per_task() {
        let oom = || Some(MlError::OutOfMemory("x".into()));
        assert_eq!(
            ask(vec![Fake("a", Quality::High, None), Fake("b", Quality::Basic, None)])
                .await
                .unwrap(),
            Lang::Ja
        );
        assert_eq!(
            ask(vec![Fake("a", Quality::High, oom()), Fake("b", Quality::Basic, None)])
                .await
                .unwrap(),
            Lang::Ko
        );
        assert_eq!(
            ask(vec![Fake("a", Quality::None, None), Fake("b", Quality::Basic, None)])
                .await
                .unwrap(),
            Lang::Ko
        );
        assert!(matches!(
            ask(vec![
                Fake("a", Quality::High, oom()),
                Fake("b", Quality::Basic, Some(MlError::ModelFailed("y".into())))
            ])
            .await,
            Err(MlError::OutOfMemory(_))
        ));
        assert!(matches!(
            ask(vec![
                Fake("a", Quality::High, Some(MlError::Cancelled)),
                Fake("b", Quality::Basic, None)
            ])
            .await,
            Err(MlError::Cancelled)
        ));
        assert!(matches!(ask(vec![]).await, Err(MlError::Unsupported(_))));
    }
}
