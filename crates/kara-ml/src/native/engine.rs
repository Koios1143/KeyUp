use super::{ctc, energy, ffmpeg, models, notes};
use crate::{
    engine::*,
    error::{MlError, Result},
    heard::{HeardSegment, HeardToken},
    models::ModelStore,
    tools::ToolProvider,
};
use async_trait::async_trait;
use kara_core::{F0Track, Lang, StemKind};
use ort::session::Session;
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::runtime::Handle;

/// How long a model stays in memory without work.
const KEEP: Duration = Duration::from_secs(60);
const RUNTIME: &str = "onnxruntime";
/// Separation, unless the settings name [`CLEAN`].
const FAST: &str = "htdemucs-ft-vocals-onnx";
const CLEAN: &str = "melband-roformer-kim-onnx";
/// Lead and backing: the graph is ours, the weights are the published checkpoint.
const SPLIT: &str = "bs-roformer-karaoke-anvuew-cpu";
const SPLIT_GRAPH: &[u8] = include_bytes!("../../assets/karaoke_split.onnx");
const F0: &str = "swift-f0-onnx";
/// Version 2 on purpose: on singing, version 1 answered most windows with nothing but blanks, in
/// full precision as well. The 1B model in int8 is smaller than the only 300M v2 export.
const CTC: &str = "omnilingual-ctc-1b-v2-onnx";

/// Maps a character to another common spelling of it (traditional → simplified).
pub type CharVariant = Arc<dyn Fn(char) -> char + Send + Sync>;

/// CPU engine. Separation takes about half the length of the song, with the cleaner model one to
/// three times; telling lead from backing one to two times.
pub struct NativeEngine {
    store: Arc<ModelStore>,
    tools: Arc<dyn ToolProvider>,
    threads: usize,
    /// Shared part of neighbouring separation segments. More is slower and slightly cleaner.
    overlap: f32,
    variant: CharVariant,
    separation: Mutex<&'static str>,
    split: AtomicBool,
    /// Only the last used model stays in memory.
    loaded: Arc<Mutex<Option<(&'static str, models::Loaded)>>>,
    /// Counts inferences. If it stays the same for a while, the model is dropped.
    used: Arc<AtomicU64>,
    /// One inference at a time; it already uses all threads.
    turn: tokio::sync::Mutex<()>,
}

impl NativeEngine {
    pub fn new(store: Arc<ModelStore>, tools: Arc<dyn ToolProvider>) -> Self {
        // Half of the logical processors: usually all physical cores, and the machine stays usable.
        let threads = std::thread::available_parallelism().map_or(4, |n| (n.get() / 2).max(1));
        Self {
            store,
            tools,
            threads,
            overlap: 0.25,
            variant: Arc::new(|c| c),
            separation: Mutex::new(FAST),
            split: AtomicBool::new(true),
            loaded: Default::default(),
            used: Default::default(),
            turn: Default::default(),
        }
    }
    pub fn with_char_variant(mut self, v: CharVariant) -> Self {
        self.variant = v;
        self
    }
    pub fn with_threads(mut self, n: usize) -> Self {
        self.threads = n.max(1);
        self
    }
    fn separator(&self) -> &'static str {
        *self.separation.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn dylib_override() -> Option<PathBuf> {
        std::env::var_os("KARAOKE_ORT_DYLIB").map(PathBuf::from).filter(|p| p.is_file())
    }

    /// Runs `f` with the session of `model` on a blocking thread.
    async fn with<T: Send + 'static>(
        &self,
        model: &'static str,
        file: &str,
        ctx: &TaskCtx,
        f: impl FnOnce(&mut Session, &Handle) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let dylib = match Self::dylib_override() {
            Some(p) => p,
            None => self.store.installed(RUNTIME)?.join(if cfg!(windows) {
                "onnxruntime.dll"
            } else if cfg!(target_os = "macos") {
                "libonnxruntime.dylib"
            } else {
                "libonnxruntime.so"
            }),
        };
        let path = self.store.installed(model)?.join(file);
        let _turn = tokio::select! { _ = ctx.cancel.cancelled() => return Err(MlError::Cancelled), t = self.turn.lock() => t };
        let (loaded, threads) = (self.loaded.clone(), self.threads);
        let _idle = Idle { loaded: self.loaded.clone(), used: self.used.clone() };
        tokio::task::spawn_blocking(move || {
            let mut slot = loaded.lock().unwrap_or_else(|e| e.into_inner());
            if slot.as_ref().is_none_or(|(id, _)| *id != model) {
                *slot = None;
                *slot = Some((
                    model,
                    models::load(
                        &dylib,
                        &path,
                        threads,
                        match model {
                            CLEAN => models::From::Parts,
                            SPLIT => models::From::Graph(SPLIT_GRAPH),
                            _ => models::From::File,
                        },
                    )?,
                ));
            }
            let Some((_, s)) = slot.as_mut() else {
                return Err(MlError::Internal("session missing".into()));
            };
            f(&mut s.session, &Handle::current())
        })
        .await
        .map_err(|e| MlError::ModelFailed(format!("inference task: {e}")))?
    }

    /// Lead and backing, or `None` if the lead is the whole voice. The song can be sung without
    /// them, so a failure here must not throw away the vocals.
    async fn lead(
        &self,
        vocals: Arc<Vec<f32>>,
        rest: Option<Vec<f32>>,
        ctx: &TaskCtx,
    ) -> Result<Option<(Vec<f32>, Vec<f32>)>> {
        let (c, v, overlap) = (ctx.clone(), vocals.clone(), self.overlap);
        let run = move |s: &mut Session, rt: &Handle| {
            models::lead(s, &v, rest.as_deref(), overlap, rt, &c.cancel, &|i, n| {
                c.emit(TaskEvent::Progress {
                    value: 0.42 + i as f32 / n as f32 * 0.54,
                    done: Some(i as u32),
                    total: Some(n as u32),
                })
            })
        };
        let lead = match self.with(SPLIT, "karaoke_bs_roformer_anvuew.ckpt", ctx, run).await {
            Ok(l) => l,
            Err(MlError::Cancelled) => return Err(MlError::Cancelled),
            Err(e) => {
                tracing::warn!(error = %e, "lead and backing stay together");
                return Ok(None);
            }
        };
        if no_lead(&vocals, &lead) {
            tracing::info!("the voice was taken for backing: lead is the whole vocal track");
            return Ok(None);
        }
        let backing = vocals.iter().zip(&lead).map(|(v, l)| v - l).collect();
        Ok(Some((lead, backing)))
    }

    async fn emissions(
        &self,
        input: PathBuf,
        symbols: Vec<char>,
        ctx: &TaskCtx,
    ) -> Result<(ctc::Emissions, Vec<f32>)> {
        let ff = self.tools.ffmpeg(ctx).await?;
        let x = ffmpeg::decode(&ff, &input, 16_000, 1, ctx).await?;
        let db = energy::rms_db(&x, 160);
        if x.len() < 1600 {
            return Err(MlError::InvalidInput("audio is too short".into()));
        }
        let tokens = self.store.installed(CTC)?.join("tokens.txt");
        let vocab = models::Vocab::parse(&tokio::fs::read_to_string(tokens).await?)?;
        let (c, variant) = (ctx.clone(), self.variant.clone());
        let em = self
            .with(CTC, "model.int8.onnx", ctx, move |s, rt| {
                models::emissions(
                    s,
                    &vocab,
                    &x,
                    symbols.into_iter(),
                    &*variant,
                    rt,
                    &c.cancel,
                    |i, n| {
                        c.emit(TaskEvent::Progress {
                            value: i as f32 / n.max(1) as f32 * 0.95,
                            done: Some(i as u32),
                            total: Some(n as u32),
                        })
                    },
                )
            })
            .await?;
        Ok((em, db))
    }
}

/// Choirs, and some solo singers, end up in "backing" as a whole. The lead must sound during at
/// least half of the sung time to be worth using.
fn no_lead(vocals: &[f32], lead: &[f32]) -> bool {
    let level = |x: &[f32]| {
        energy::rms_db(
            &x.chunks_exact(2).map(|f| (f[0] + f[1]) / 2.0).collect::<Vec<_>>(),
            models::SEP_RATE as usize / 10,
        )
    };
    let (v, l) = (level(vocals), level(lead));
    let mut order = v.clone();
    order.sort_by(f32::total_cmp);
    let floor = order.get(order.len() * 95 / 100).map_or(-55.0, |p| (p - 25.0).max(-55.0));
    let sung: Vec<bool> =
        v.iter().zip(&l).filter(|x| *x.0 > floor).map(|(v, l)| *l > v - 15.0).collect();
    !sung.is_empty() && sung.iter().filter(|x| **x).count() * 2 < sung.len()
}

/// Drops the model some time after the last use, however that ended: a gigabyte is a lot for a
/// small computer.
struct Idle {
    loaded: Arc<Mutex<Option<(&'static str, models::Loaded)>>>,
    used: Arc<AtomicU64>,
}
impl Drop for Idle {
    fn drop(&mut self) {
        let Ok(rt) = Handle::try_current() else { return };
        let (loaded, used) = (self.loaded.clone(), self.used.clone());
        let mine = used.fetch_add(1, Ordering::Relaxed) + 1;
        rt.spawn(async move {
            tokio::time::sleep(KEEP).await;
            // If something is running now, it asks again later.
            let _ = tokio::task::spawn_blocking(move || {
                if used.load(Ordering::Relaxed) == mine
                    && let Ok(mut s) = loaded.try_lock()
                {
                    *s = None
                }
            })
            .await;
        });
    }
}

/// Splits greedy output at pauses, and long stretches at their widest gap.
fn segments(em: &ctc::Emissions, lang: Lang) -> Vec<HeardSegment> {
    let sym = ctc::greedy(em);
    let mut out: Vec<HeardSegment> = vec![];
    for (c, a, b) in sym {
        let gap = out.last().map_or(u32::MAX, |s| a.saturating_sub(s.end_ms));
        let long = out.last().is_some_and(|s| a - s.start_ms > 9000);
        if c == ' ' {
            if let Some(s) = out.last_mut()
                && gap <= 700
                && !s.text.ends_with(' ')
            {
                s.text.push(' ');
                if let Some(t) = s.tokens.last_mut() {
                    t.text.push(' ')
                }
            }
            continue;
        }
        if gap > 700 || (long && gap > 200) {
            out.push(HeardSegment {
                start_ms: a,
                end_ms: b,
                text: String::new(),
                tokens: vec![],
                lang,
            })
        }
        let Some(s) = out.last_mut() else { continue };
        s.end_ms = b;
        // Letters join into words; each CJK character is a token.
        let joins = c.is_alphabetic()
            && !is_cjk(c)
            && s.tokens.last().is_some_and(|t| {
                t.text
                    .chars()
                    .last()
                    .is_some_and(|p| (p.is_alphabetic() && !is_cjk(p)) || p == '\'')
            });
        match s.tokens.last_mut() {
            Some(t) if joins || c == '\'' => {
                t.text.push(c);
                t.end_ms = b
            }
            _ => s.tokens.push(HeardToken {
                text: c.into(),
                start_ms: a,
                end_ms: b,
                confidence: 0.4,
            }),
        }
        s.text.push(c);
    }
    for s in &mut out {
        s.text = s.text.trim_end().into()
    }
    out
}

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}')
}

/// Language from the script of the recognised text. Cannot tell Cantonese from Mandarin.
fn script_lang(text: impl Iterator<Item = char>) -> (Lang, f32) {
    let (mut han, mut kana, mut hangul, mut latin, mut other) = (0f32, 0f32, 0f32, 0f32, 0f32);
    for c in text.filter(|c| c.is_alphabetic()) {
        match c {
            '\u{3040}'..='\u{30ff}' => kana += 1.0,
            '\u{ac00}'..='\u{d7af}' => hangul += 1.0,
            _ if is_cjk(c) => han += 1.0,
            'a'..='z' => latin += 0.25,
            _ => other += 0.5,
        }
    }
    let all = han + kana + hangul + latin + other;
    if all < 5.0 {
        return (Lang::Unknown, 0.0);
    }
    // A Mandarin song has almost no kana, so a fifth is enough to call it Japanese.
    if kana > all * 0.2 {
        return (Lang::Ja, ((kana + han) / all).min(0.9));
    }
    [(Lang::Zh, han), (Lang::Ko, hangul), (Lang::En, latin), (Lang::Other, other)]
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map_or((Lang::Unknown, 0.0), |(l, n)| {
            (l, (n / all * if l == Lang::Zh { 0.8 } else { 0.7 }).min(0.9))
        })
}

#[async_trait]
impl MlEngine for NativeEngine {
    fn name(&self) -> &'static str {
        "native"
    }

    fn configure(&self, s: &kara_core::ModelSettings) {
        let id = self
            .store
            .manifest()
            .native_separator(&s.overrides)
            .map_or(FAST, |m| if m.id == CLEAN { CLEAN } else { FAST });
        *self.separation.lock().unwrap_or_else(|e| e.into_inner()) = id;
        self.split.store(s.split_backing, Ordering::Relaxed);
    }

    async fn capabilities(&self) -> Capabilities {
        let has = |id: &str| self.store.manifest().get(id).is_some_and(|m| !m.files.is_empty());
        if !(has(RUNTIME) || Self::dylib_override().is_some()) {
            return Capabilities {
                notes: vec!["ONNX Runtime has no build for this platform".into()],
                ..Default::default()
            };
        }
        let q = |id| if has(id) { Quality::Basic } else { Quality::None };
        Capabilities {
            languages: vec![],
            separate: if has(self.separator()) { Quality::High } else { Quality::None },
            split_backing: has(SPLIT) && self.split.load(Ordering::Relaxed),
            transcribe: q(CTC),
            align: q(CTC),
            melody: q(F0),
            detect_language: q(CTC),
            notes: vec!["native engine: recognition is only good enough to compare lyrics".into()],
        }
    }

    async fn needs(&self, w: Work) -> Needs {
        let model = match w {
            Work::Separate => self.separator(),
            Work::Melody => F0,
            _ => CTC,
        };
        let runtime = Self::dylib_override().is_none().then_some(RUNTIME);
        let split = (w == Work::Separate && self.split.load(Ordering::Relaxed)).then_some(SPLIT);
        let missing = runtime
            .into_iter()
            .chain([model])
            .chain(split)
            .filter(|id| !self.store.is_ready(id))
            .filter_map(|id| self.store.spec(id).ok())
            .map(|m| self.store.needed(m))
            .collect();
        Needs { missing, ..Default::default() }
    }

    async fn separate(&self, req: SeparateRequest, ctx: &TaskCtx) -> Result<SeparateOutput> {
        let ff = self.tools.ffmpeg(ctx).await?;
        let mix = Arc::new(ffmpeg::decode(&ff, &req.input, models::SEP_RATE, 2, ctx).await?);
        if mix.len() < 2 * 4410 {
            return Err(MlError::InvalidInput("audio is too short".into()));
        }
        let frames = ffmpeg::frames_48k(&ff, &req.input, ctx).await?;
        let (c, m, overlap) = (ctx.clone(), mix.clone(), self.overlap);
        let model = self.separator();
        let split = self.split.load(Ordering::Relaxed) && self.store.is_ready(SPLIT);
        let share = if split { 0.4 } else { 0.95 };
        let run = move |s: &mut Session, rt: &Handle| {
            (if model == FAST { models::separate_fast } else { models::separate })(
                s,
                &m,
                overlap,
                rt,
                &c.cancel,
                &|i, n| {
                    c.emit(TaskEvent::Progress {
                        value: i as f32 / n as f32 * share,
                        done: Some(i as u32),
                        total: Some(n as u32),
                    })
                },
            )
        };
        let vocals = self.with(model, "model.onnx", ctx, run).await?;
        let mut inst = Arc::try_unwrap(mix).unwrap_or_else(|m| m.to_vec());
        for (m, v) in inst.iter_mut().zip(&vocals) {
            *m -= v
        }
        tokio::fs::create_dir_all(&req.out_dir).await?;
        let mut out = SeparateOutput { quality: Quality::High, ..Default::default() };
        for (k, data) in [(StemKind::Instrumental, &inst), (StemKind::Vocals, &vocals)] {
            ctx.check()?;
            let p = req.out_dir.join(format!("{}.flac", k.key()));
            ffmpeg::encode_flac(&ff, data, models::SEP_RATE, frames, &p).await?;
            out.files.insert(k.key(), p);
        }
        let lead = if split {
            self.lead(Arc::new(vocals), (model == FAST).then_some(inst), ctx).await?
        } else {
            None
        };
        match lead {
            Some((lead, backing)) => {
                for (k, data) in [(StemKind::Lead, &lead), (StemKind::Backing, &backing)] {
                    ctx.check()?;
                    let p = req.out_dir.join(format!("{}.flac", k.key()));
                    ffmpeg::encode_flac(&ff, data, models::SEP_RATE, frames, &p).await?;
                    out.files.insert(k.key(), p);
                }
            }
            None => {
                out.files.insert(StemKind::Lead.key(), out.files[StemKind::Vocals.key()].clone());
            }
        }
        ctx.progress(1.0);
        Ok(out)
    }

    async fn transcribe(&self, req: TranscribeRequest, ctx: &TaskCtx) -> Result<Transcript> {
        let (em, _) = self.emissions(req.input, vec![], ctx).await?;
        let lang = if req.lang == Lang::Unknown {
            script_lang(em.greedy.iter().flatten().copied()).0
        } else {
            req.lang
        };
        Ok(Transcript { lang, segments: segments(&em, lang), quality: Quality::Basic })
    }

    async fn align(&self, req: AlignRequest, ctx: &TaskCtx) -> Result<Alignment> {
        let symbols: Vec<char> = req
            .lines
            .iter()
            .flat_map(|l| l.tokens.iter().flat_map(|t| ctc::normalize(t)))
            .collect();
        let (em, db) = match self.emissions(req.input.clone(), symbols, ctx).await {
            Ok((em, db)) => (Some(em), db),
            Err(e) if e.allows_fallback() => {
                tracing::warn!(error = %e, "no CTC model, timing lines by level only");
                (
                    None,
                    energy::rms_db(
                        &ffmpeg::decode(&self.tools.ffmpeg(ctx).await?, &req.input, 16_000, 1, ctx)
                            .await?,
                        160,
                    ),
                )
            }
            Err(e) => return Err(e),
        };
        let lines = tokio::task::spawn_blocking(move || {
            em.and_then(|em| ctc::align(&em, &req.lines))
                .or_else(|| energy::align(&req.lines, &energy::phrases(&db, 10.0, 350.0)))
        })
        .await
        .map_err(|e| MlError::Internal(e.to_string()))?
        .ok_or_else(|| MlError::ModelFailed("the vocals contain nothing to align".into()))?;
        Ok(Alignment { lines, quality: Quality::Basic })
    }

    async fn melody(&self, req: MelodyRequest, ctx: &TaskCtx) -> Result<Melody> {
        let x = Arc::new(
            ffmpeg::decode(&self.tools.ffmpeg(ctx).await?, &req.input, 16_000, 1, ctx).await?,
        );
        let (c, a) = (ctx.cancel.clone(), x.clone());
        let f = self.with(F0, "model.onnx", ctx, move |s, _| models::swift_f0(s, &a, &c)).await?;
        ctx.progress(0.9);
        let db = energy::rms_db(&x, models::F0_HOP);
        let loud = db.iter().copied().fold(-120.0, f32::max);
        // Residue of the accompaniment is quiet but often pitched.
        let voiced =
            |i: usize, c: f32| c >= 0.5 && db.get(i).is_some_and(|d| *d > (loud - 45.0).max(-60.0));
        let cents = f
            .iter()
            .enumerate()
            .map(|(i, (hz, c))| {
                if voiced(i, *c) && *hz > 0.0 {
                    ((69.0 + 12.0 * (hz / 440.0).log2()) * 100.0).round().clamp(1.0, 12_800.0)
                        as u16
                } else {
                    0
                }
            })
            .collect::<Vec<_>>();
        let rms_db = (0..cents.len())
            .map(|i| db.get(i).copied().unwrap_or(-120.0).clamp(-120.0, 0.0).round() as i8)
            .collect();
        let f0 = F0Track { hop_ms: models::F0_HOP as f32 / 16.0, cents, rms_db };
        let conf: Vec<f32> = f.iter().map(|x| x.1).collect();
        let notes = notes::segment(&f0, &conf);
        ctx.progress(1.0);
        Ok(Melody {
            f0,
            notes,
            bpm: req.bpm,
            beats_ms: vec![],
            downbeats_ms: vec![],
            talk: None,
            quality: Quality::Basic,
        })
    }

    async fn detect_language(&self, input: PathBuf, ctx: &TaskCtx) -> Result<(Lang, f32)> {
        let (em, _) = self.emissions(input, vec![], ctx).await?;
        Ok(script_lang(em.greedy.iter().flatten().copied()))
    }

    async fn unload(&self) -> Result<()> {
        let l = self.loaded.clone();
        tokio::task::spawn_blocking(move || *l.lock().unwrap_or_else(|e| e.into_inner()) = None)
            .await
            .map_err(|e| MlError::Internal(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn language_from_script() {
        assert_eq!(script_lang("我爱你爱着你".chars()).0, Lang::Zh);
        assert_eq!(script_lang("君の名前を呼ぶ".chars()).0, Lang::Ja);
        assert_eq!(script_lang("사랑해요정말".chars()).0, Lang::Ko);
        assert_eq!(script_lang("when the saints go marching in".chars()).0, Lang::En);
        assert_eq!(script_lang("a".chars()).0, Lang::Unknown);
    }
    #[test]
    fn a_choir_is_no_lead() {
        let sing = |db: f32| -> Vec<f32> {
            (0..88_200 * 4)
                .map(|i| {
                    if (i / 88_200) % 2 == 0 {
                        0.0
                    } else {
                        10f32.powf(db / 20.0) * (i as f32 * 0.05).sin()
                    }
                })
                .collect()
        };
        assert!(no_lead(&sing(-12.0), &sing(-40.0)));
        assert!(!no_lead(&sing(-12.0), &sing(-15.0)));
        assert!(!no_lead(&vec![0.0; 88_200], &vec![0.0; 88_200]));
    }
    #[test]
    fn segments_join_letters_and_split_at_pauses() {
        let g: Vec<Option<char>> = "oh  my"
            .chars()
            .map(Some)
            .chain(std::iter::repeat_n(None, 60))
            .chain("我爱".chars().map(Some))
            .collect();
        let em = ctc::Emissions {
            hop_ms: 20.0,
            blank: vec![0.0; g.len()],
            greedy: g,
            ..Default::default()
        };
        let s = segments(&em, Lang::Zh);
        assert_eq!(s.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["oh my", "我爱"]);
        assert_eq!((s[0].tokens.len(), s[1].tokens.len()), (2, 2));
    }
}
