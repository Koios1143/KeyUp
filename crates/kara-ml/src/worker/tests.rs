use super::*;
use crate::{
    MlEngine, MlError, ModelStore, Needs, Pair, PairRequest, Quality, SeparateRequest, TaskCtx,
    TaskEvent, TranscribeRequest, Voices, VoicesRequest, VramProbe, Work,
    gate::{GateConfig, GpuGate},
    models::{EngineKind, Manifest},
};
use async_trait::async_trait;
use kara_core::{AppSettings, Lang, ModelTier, NeededItem, Scenario};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};
use tokio_util::sync::CancellationToken;

/// What the fake does with a request.
#[derive(Clone, Debug)]
enum Do {
    Reply(Value),
    Fail(&'static str),
    Crash,
    Ignore,
    /** Progress, then waits for cancel */
    Block,
    Wait,
}
type Script = Arc<dyn Fn(usize, &str, &Value) -> Do + Send + Sync>;

#[derive(Clone)]
struct Fake {
    script: Script,
    starts: Arc<AtomicUsize>,
    stops: Arc<AtomicUsize>,
    log: Arc<Mutex<Vec<String>>>,
    fail_starts: usize,
    garbage: bool,
}
impl Fake {
    fn new(script: impl Fn(usize, &str, &Value) -> Do + Send + Sync + 'static) -> Self {
        Self {
            script: Arc::new(script),
            starts: Default::default(),
            stops: Default::default(),
            log: Default::default(),
            fail_starts: 0,
            garbage: false,
        }
    }
    fn started(&self) -> usize {
        self.starts.load(Ordering::SeqCst)
    }
}
struct FakeProcess(Arc<AtomicUsize>);
#[async_trait]
impl Process for FakeProcess {
    async fn stop(&mut self, _: Duration) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[async_trait]
impl Launcher for Fake {
    async fn launch(&self) -> crate::Result<Launched> {
        let n = self.starts.fetch_add(1, Ordering::SeqCst);
        if n < self.fail_starts {
            return Err(MlError::Worker("no".into()));
        }
        let (a, b) = tokio::io::duplex(1 << 16);
        let (c, d) = tokio::io::duplex(1 << 16);
        let me = self.clone();
        tokio::spawn(async move { me.serve(n, b, c).await });
        Ok(Launched {
            stdin: Box::new(a),
            stdout: Box::new(d),
            process: Box::new(FakeProcess(self.stops.clone())),
        })
    }
}
impl Fake {
    async fn serve(self, n: usize, stdin: DuplexStream, mut out: DuplexStream) {
        if self.garbage {
            let _ = out.write_all(b"Loading weights 100%\n\xff\xfe\n").await;
        }
        let _ = out.write_all(b"{\"event\":\"ready\",\"version\":1}\n").await;
        let mut lines = BufReader::new(stdin).lines();
        let mut blocked = None;
        while let Ok(Some(l)) = lines.next_line().await {
            let r: Value = serde_json::from_str(&l).unwrap();
            let (id, method) = (r["id"].clone(), r["method"].as_str().unwrap().to_string());
            self.log.lock().unwrap().push(method.clone());
            let msgs = if method == "cancel" {
                let mut m = vec![json!({"id": id, "result": {}})];
                if blocked.take() == Some(r["params"]["target"].clone()) {
                    m.insert(0, json!({"id": r["params"]["target"], "error": {"code": "cancelled", "message": ""}}))
                }
                m
            } else {
                match (self.script)(n, &method, &r["params"]) {
                    Do::Reply(v) => vec![
                        json!({"id": id, "event": "progress", "value": 0.5, "done": 1, "total": 2}),
                        json!({"id": id, "result": v}),
                    ],
                    Do::Fail(code) => {
                        vec![json!({"id": id, "error": {"code": code, "message": "m"}})]
                    }
                    Do::Wait => {
                        let w = json!({"id": id, "event": "waiting_for_gpu", "needed_mb": 5000, "free_mb": 300});
                        vec![
                            w.clone(),
                            w,
                            json!({"id": id, "event": "progress", "value": 0.5}),
                            json!({"id": id, "result": {}}),
                        ]
                    }
                    Do::Crash => return,
                    Do::Ignore => vec![],
                    Do::Block => {
                        blocked = Some(id.clone());
                        vec![json!({"id": id, "event": "progress", "value": 0.1})]
                    }
                }
            };
            for m in msgs {
                if out.write_all(format!("{m}\n").as_bytes()).await.is_err() {
                    return;
                }
            }
        }
    }
}

fn quick() -> SupervisorConfig {
    let ms = Duration::from_millis;
    SupervisorConfig {
        timeouts: Timeouts { ready: ms(500), stall: ms(150), cancel: ms(100) },
        idle: Duration::from_secs(60),
        backoff: ms(5),
        backoff_max: ms(20),
        start_attempts: 3,
        crash_retries: 1,
    }
}
fn collecting() -> (TaskCtx, Arc<Mutex<Vec<TaskEvent>>>) {
    let ev = Arc::new(Mutex::new(vec![]));
    let e = ev.clone();
    (TaskCtx::new(CancellationToken::new(), move |x| e.lock().unwrap().push(x)), ev)
}

#[tokio::test]
async fn replies_progress_and_noise_on_stdout() {
    let mut f = Fake::new(|_, _, p| Do::Reply(p.clone()));
    f.garbage = true;
    let s = Supervisor::new(Arc::new(f), quick());
    let (ctx, ev) = collecting();
    assert_eq!(s.call("echo", json!({"a": "歌"}), &ctx).await.unwrap(), json!({"a": "歌"}));
    assert_eq!(
        ev.lock().unwrap()[0],
        TaskEvent::Progress { value: 0.5, done: Some(1), total: Some(2) }
    );
}
#[tokio::test]
async fn requests_are_multiplexed() {
    let s = Supervisor::new(
        Arc::new(Fake::new(|_, m, p| if m == "slow" { Do::Block } else { Do::Reply(p.clone()) })),
        quick(),
    );
    let ctx = TaskCtx::new(CancellationToken::new(), |_| {});
    let (s2, c2) = (s.clone(), ctx.clone());
    let slow = tokio::spawn(async move { s2.call("slow", json!({}), &c2).await });
    for i in 0..5 {
        assert_eq!(s.call("echo", json!(i), &TaskCtx::detached()).await.unwrap(), json!(i))
    }
    ctx.cancel.cancel();
    assert!(matches!(slow.await.unwrap(), Err(MlError::Cancelled)));
    assert!(s.is_running(), "a confirmed cancel keeps the process");
}
#[tokio::test]
async fn restarts_after_a_crash_and_gives_up_on_repeated_ones() {
    let f = Fake::new(|n, _, _| if n == 0 { Do::Crash } else { Do::Reply(json!(n)) });
    let s = Supervisor::new(Arc::new(f.clone()), quick());
    assert_eq!(s.call("x", json!({}), &TaskCtx::detached()).await.unwrap(), json!(1));
    let f = Fake::new(|_, _, _| Do::Crash);
    let s = Supervisor::new(Arc::new(f.clone()), quick());
    assert!(matches!(s.call("x", json!({}), &TaskCtx::detached()).await, Err(MlError::Worker(_))));
    assert_eq!(f.started(), 2);
}
#[tokio::test]
async fn retries_starting_but_not_forever() {
    let mut f = Fake::new(|_, _, _| Do::Reply(json!(1)));
    f.fail_starts = 2;
    assert!(
        Supervisor::new(Arc::new(f.clone()), quick())
            .call("x", json!({}), &TaskCtx::detached())
            .await
            .is_ok()
    );
    f.fail_starts = 100;
    f.starts.store(0, Ordering::SeqCst);
    assert!(
        Supervisor::new(Arc::new(f.clone()), quick())
            .call("x", json!({}), &TaskCtx::detached())
            .await
            .is_err()
    );
    assert_eq!(f.started(), 3);
}
#[tokio::test]
async fn hung_process_is_stopped() {
    let f = Fake::new(|_, _, _| Do::Ignore);
    let s = Supervisor::new(Arc::new(f.clone()), quick());
    assert!(matches!(s.call("x", json!({}), &TaskCtx::detached()).await, Err(MlError::Timeout(_))));
    assert_eq!(f.stops.load(Ordering::SeqCst), 1);
    // Unconfirmed cancel: still reported as cancelled, and the process goes away.
    let ctx = TaskCtx::detached();
    let c = ctx.cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(30)).await;
        c.cancel()
    });
    assert!(matches!(s.call("x", json!({}), &ctx).await, Err(MlError::Cancelled)));
    assert_eq!(f.stops.load(Ordering::SeqCst), 2);
}
#[tokio::test]
async fn idle_process_exits_and_comes_back() {
    let f = Fake::new(|_, _, _| Do::Reply(json!(1)));
    let s = Supervisor::new(
        Arc::new(f.clone()),
        SupervisorConfig { idle: Duration::from_millis(40), ..quick() },
    );
    s.call("x", json!({}), &TaskCtx::detached()).await.unwrap();
    assert!(s.is_running());
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!s.is_running());
    s.call("x", json!({}), &TaskCtx::detached()).await.unwrap();
    assert_eq!(f.started(), 2);
}

// ---- engine ----
struct Vram(AtomicU32);
#[async_trait]
impl VramProbe for Vram {
    async fn vram(&self) -> Option<(u32, u32)> {
        Some((12000, self.0.load(Ordering::SeqCst)))
    }
}

struct Rig {
    engine: WorkerEngine,
    vram: Arc<Vram>,
    fake: Fake,
    dir: tempfile::TempDir,
    settings: kara_core::ModelSettings,
}
fn rig(script: impl Fn(usize, &str, &Value) -> Do + Send + Sync + 'static) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let manifest = Manifest::parse(r#"{ "models": [
        { "id": "sep", "tasks": ["separation"], "tier": "max", "family": "separation", "vram_mb": 5000, "files": [{ "path": "m", "url": "https://h/m", "bytes": 1 }] },
        { "id": "sep2", "tasks": ["separation"], "tier": "standard", "family": "separation", "files": [{ "path": "m", "url": "https://h/m", "bytes": 1 }] },
        { "id": "kar", "tasks": ["separation.karaoke"], "tier": "max", "family": "separation", "files": [{ "path": "m", "url": "https://h/m", "bytes": 1 }] },
        { "id": "voi", "tasks": ["separation.voices"], "tier": "max", "family": "separation", "files": [{ "path": "m", "url": "https://h/m", "bytes": 1 }] },
        { "id": "two", "tasks": ["separation.duet"], "tier": "max", "family": "separation", "files": [{ "path": "m", "url": "https://h/m", "bytes": 1 }] },
        { "id": "qwen", "tasks": ["asr.zh", "asr.other", "lid"], "tier": "max", "family": "qwen", "vram_mb": 7000, "vram_min_mb": 5500, "files": [{ "path": "m", "url": "https://h/m", "bytes": 1 }] },
        { "id": "ears", "tasks": ["lid"], "tier": "max", "family": "ears", "vram_mb": 2000, "files": [{ "path": "m", "url": "https://h/m", "bytes": 1 }] } ],
        "defaults": { "max": { "lid": "ears", "asr.zh": "qwen" } } }"#, EngineKind::Worker).unwrap();
    for id in ["sep", "kar", "voi", "qwen"] {
        std::fs::create_dir_all(dir.path().join(id)).unwrap();
        std::fs::write(dir.path().join(id).join("m"), "x").unwrap()
    }
    let store = ModelStore::with_manifest(dir.path(), manifest);
    let vram = Arc::new(Vram(AtomicU32::new(12000)));
    let gate = GpuGate::with_probe(
        GateConfig { start_mb: None, wait: true, poll: Duration::from_millis(5), max_wait: None },
        vram.clone(),
    );
    let mut settings = AppSettings::for_scenario(Scenario::Personal, String::new()).models;
    settings.tier = ModelTier::Max;
    let mut paths = WorkerPaths::new(dir.path().join("data"), dir.path());
    paths.python_override = Some("python".into());
    paths.source_override = Some(dir.path().into());
    let fake = Fake::new(script);
    let set = settings.clone();
    let engine = WorkerEngine::with_launcher(
        Arc::new(WorkerEnv::new(paths, Arc::new(crate::StaticTools::default()), Accelerator::Cuda)),
        Arc::new(fake.clone()),
        quick(),
        store,
        gate,
        settings,
    );
    Rig { engine, vram, fake, dir, settings: set }
}

#[tokio::test]
async fn a_duet_is_split_if_the_model_is_there() {
    let r = rig(|_, m, p| {
        assert_eq!((m, p["model"].as_str()), ("split_voices", Some("voi")));
        if p["input"] == "solo" {
            return Do::Reply(json!({"files": null, "shares": [0, 1, 0, 0]}));
        }
        let out = std::path::PathBuf::from(p["out_dir"].as_str().unwrap());
        for n in ["male.flac", "female.flac"] {
            std::fs::write(out.join(n), "").unwrap()
        }
        Do::Reply(json!({"files": {"male": out.join("male.flac"), "female": "female.flac"}}))
    });
    let dir = r.dir.path();
    let ask = |input: &str| {
        let q = VoicesRequest { input: input.into(), out_dir: dir.into(), expected: false };
        async { r.engine.split_voices(q, &TaskCtx::detached()).await }
    };
    assert_eq!(ask("solo").await.unwrap(), None);
    assert_eq!(
        ask("duet").await.unwrap(),
        Some(Voices { male: dir.join("male.flac"), female: dir.join("female.flac") })
    );
    assert_eq!(r.engine.duet_model(), None);
    std::fs::remove_file(dir.join("voi/m")).unwrap();
    assert!(matches!(ask("duet").await, Err(MlError::ModelMissing(_))));
    assert_eq!(r.engine.duet_model().as_deref(), Some("voi"));
    assert_eq!(
        r.engine.needs(Work::Separate).await,
        Needs { substitute: true, ..Default::default() },
        "an import does not ask for it"
    );
}
#[tokio::test]
async fn two_voices_are_split_if_the_model_is_there() {
    let r = rig(|_, m, p| {
        assert_eq!(
            (m, p["model"].as_str(), p["lead"].as_str(), &p["spots"], &p["expected"]),
            ("split_duet", Some("two"), Some("lead"), &json!([1200]), &json!(false))
        );
        if p["input"] == "solo" {
            return Do::Reply(json!({"files": null, "shares": [0.01], "breaks": []}));
        }
        let out = std::path::PathBuf::from(p["out_dir"].as_str().unwrap());
        for n in ["voice-1.flac", "voice-2.flac"] {
            std::fs::write(out.join(n), "").unwrap()
        }
        Do::Reply(
            json!({"files": {"1": out.join("voice-1.flac"), "2": "voice-2.flac"}, "breaks": [9050]}),
        )
    });
    let dir = r.dir.path();
    let ask = |input: &str| {
        let q = PairRequest {
            input: input.into(),
            lead: "lead".into(),
            out_dir: dir.into(),
            spots: vec![1200],
            expected: false,
        };
        async { r.engine.split_pair(q, &TaskCtx::detached()).await }
    };
    assert!(matches!(ask("duet").await, Err(MlError::ModelMissing(_))));
    assert_eq!(r.engine.pair_model().as_deref(), Some("two"));
    std::fs::create_dir_all(dir.join("two")).unwrap();
    std::fs::write(dir.join("two/m"), "x").unwrap();
    assert_eq!((ask("solo").await.unwrap(), r.engine.pair_model()), (None, None));
    assert_eq!(
        ask("duet").await.unwrap(),
        Some(Pair {
            voices: [dir.join("voice-1.flac"), dir.join("voice-2.flac")],
            breaks: vec![9050]
        })
    );
}
#[tokio::test]
async fn separate_checks_the_reported_files() {
    let r = rig(|_, m, p| {
        assert_eq!((m, p["model"].as_str()), ("separate", Some("sep")));
        let out = std::path::PathBuf::from(p["out_dir"].as_str().unwrap());
        std::fs::write(out.join("i.flac"), "").unwrap();
        std::fs::write(out.join("v.flac"), "").unwrap();
        Do::Reply(
            json!({"files": {"instrumental": out.join("i.flac"), "vocals": out.join("v.flac"), "backing": null}}),
        )
    });
    let req = SeparateRequest { input: "in".into(), out_dir: r.dir.path().into(), lang: Lang::Zh };
    let out = r.engine.separate(req.clone(), &TaskCtx::detached()).await.unwrap();
    assert_eq!(out.files["lead"], out.files["vocals"]);
    // Lead and backing could not be told apart: the lead is all vocals, and no silent backing track
    // is left behind.
    let r = rig(|_, _, p| {
        let out = std::path::PathBuf::from(p["out_dir"].as_str().unwrap());
        let f = |n: &str| {
            let f = out.join(n);
            std::fs::write(&f, "").unwrap();
            f
        };
        Do::Reply(
            json!({"files": {"instrumental": f("i.flac"), "vocals": f("v.flac"), "lead": f("l.flac"), "backing": f("b.flac")}, "no_lead": true}),
        )
    });
    let whole = r
        .engine
        .separate(
            SeparateRequest { out_dir: r.dir.path().into(), ..req.clone() },
            &TaskCtx::detached(),
        )
        .await
        .unwrap();
    assert!(
        whole.files["lead"] == whole.files["vocals"]
            && !whole.files.contains_key("backing")
            && !r.dir.path().join("b.flac").exists()
    );
    let r =
        rig(|_, _, _| Do::Reply(json!({"files": {"instrumental": "missing.flac", "vocals": "v"}})));
    assert!(r.engine.separate(req, &TaskCtx::detached()).await.is_err());
}
/// Metal can end the process, or never answer.
#[tokio::test]
async fn a_mac_goes_on_with_the_processor() {
    for bad in [Do::Crash, Do::Ignore] {
        let seen = Arc::new(Mutex::new(vec![]));
        let (s, b) = (seen.clone(), bad.clone());
        let r = rig(move |_, m, p| {
            let cpu = p["device"] == "cpu";
            s.lock().unwrap().push((m.to_string(), cpu));
            if cpu || m != "transcribe" {
                Do::Reply(json!({"lang": "zh", "confidence": 0.9, "segments": []}))
            } else {
                b.clone()
            }
        });
        r.engine.env().set_accelerator(Accelerator::Mps);
        // Free memory is not asked for, so nothing waits for it.
        r.vram.0.store(0, Ordering::SeqCst);
        let ask = || {
            let q = TranscribeRequest { input: "in".into(), lang: Lang::Zh };
            async { r.engine.transcribe(q, &TaskCtx::detached()).await }
        };
        ask().await.unwrap();
        let first = seen.lock().unwrap().len();
        // The supervisor starts a dead worker again once, and a hung one never.
        assert_eq!(first, if matches!(bad, Do::Crash) { 3 } else { 2 });
        assert_eq!(seen.lock().unwrap().last(), Some(&("transcribe".into(), true)));
        ask().await.unwrap();
        assert_eq!(seen.lock().unwrap().len(), first + 1, "the GPU is not tried again");
        // Other work still uses it.
        std::fs::create_dir_all(r.dir.path().join("ears")).unwrap();
        std::fs::write(r.dir.path().join("ears/m"), "x").unwrap();
        r.engine.detect_language("in".into(), &TaskCtx::detached()).await.unwrap();
        assert_eq!(seen.lock().unwrap().last(), Some(&("detect_language".into(), false)));
    }
}
#[test]
fn the_accelerator_follows_the_hardware() {
    let g = |cuda, mps| kara_core::GpuInfo {
        name: "g".into(),
        vram_total_mb: 10_000,
        vram_free_mb: 0,
        cuda,
        mps,
    };
    let of = |gpus: &[kara_core::GpuInfo], t| accelerator_for(gpus, t);
    assert_eq!(of(&[g(false, true)], ModelTier::Standard), Accelerator::Mps);
    assert_eq!(of(&[g(false, true)], ModelTier::Light), Accelerator::Cpu);
    assert_eq!(of(&[g(true, false)], ModelTier::Max), Accelerator::Cuda);
    assert_eq!(of(&[g(false, false)], ModelTier::Max), Accelerator::Cpu);
    assert_eq!(of(&[], ModelTier::Max), Accelerator::Cpu);
}
#[tokio::test]
async fn out_of_memory_unloads_waits_and_retries() {
    let tries = Arc::new(AtomicUsize::new(0));
    let t = tries.clone();
    let r = rig(move |_, m, _| match m {
        "transcribe" if t.fetch_add(1, Ordering::SeqCst) == 0 => Do::Fail("gpu_out_of_memory"),
        "transcribe" => Do::Reply(
            json!({"lang": "cmn", "segments": [{"start_ms": 10.4, "end_ms": 900, "text": "你好", "tokens": [{"text": "你", "start_ms": 10, "end_ms": 400}]}]}),
        ),
        _ => Do::Reply(json!({})),
    });
    let out = r
        .engine
        .transcribe(TranscribeRequest { input: "x".into(), lang: Lang::Zh }, &TaskCtx::detached())
        .await
        .unwrap();
    assert_eq!((out.lang, out.segments[0].start_ms), (Lang::Zh, 10));
    assert_eq!(*r.fake.log.lock().unwrap(), ["transcribe", "unload", "transcribe"]);
}
#[tokio::test]
async fn waits_for_vram_and_counts_what_the_worker_holds() {
    let r = rig(|_, _, _| Do::Reply(json!({"lang": "zh", "segments": []})));
    let req = TranscribeRequest { input: "x".into(), lang: Lang::Zh };
    r.engine.transcribe(req.clone(), &TaskCtx::detached()).await.unwrap();
    // The model is loaded now, so little is free, but the same family needs no more.
    r.vram.0.store(500, Ordering::SeqCst);
    r.engine.transcribe(req.clone(), &TaskCtx::detached()).await.unwrap();
    r.engine.unload().await.unwrap();
    let (ctx, ev) = collecting();
    let v = r.vram.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(40)).await;
        v.0.store(9000, Ordering::SeqCst)
    });
    r.engine.transcribe(req, &ctx).await.unwrap();
    assert!(matches!(ev.lock().unwrap()[0], TaskEvent::WaitingForGpu { free_mb: 500, .. }));
}
/// The worker keeps some memory free for other programs and refuses to load a model into it.
#[tokio::test]
async fn waits_for_as_much_as_the_worker_wants() {
    let r = rig(|_, _, _| Do::Reply(json!({"lang": "zh", "segments": []})));
    r.vram.0.store(5500 + 400, Ordering::SeqCst);
    let (ctx, ev) = collecting();
    let v = r.vram.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(40)).await;
        v.0.store(9000, Ordering::SeqCst)
    });
    r.engine
        .transcribe(TranscribeRequest { input: "x".into(), lang: Lang::Zh }, &ctx)
        .await
        .unwrap();
    assert!(
        matches!(ev.lock().unwrap()[0], TaskEvent::WaitingForGpu { free_mb: 5900, .. }),
        "{:?}",
        ev.lock().unwrap()
    );
}
#[tokio::test]
async fn a_task_waits_for_its_turn_before_it_unloads_the_model_of_another() {
    let r = rig(|_, m, p| match m {
        "transcribe" => Do::Block,
        "separate" => {
            let out = std::path::PathBuf::from(p["out_dir"].as_str().unwrap());
            for n in ["i", "v"] {
                std::fs::write(out.join(n), "").unwrap()
            }
            Do::Reply(json!({"files": {"instrumental": out.join("i"), "vocals": out.join("v")}}))
        }
        "detect_language" => Do::Reply(json!({"lang": "zh", "confidence": 0.9})),
        _ => Do::Reply(json!({})),
    });
    let log = || r.fake.log.lock().unwrap().clone();
    // Leaves "qwen" in VRAM.
    r.engine.detect_language("x".into(), &TaskCtx::detached()).await.unwrap();
    let first = TaskCtx::new(CancellationToken::new(), |_| {});
    let (long, other) = (
        r.engine.transcribe(TranscribeRequest { input: "x".into(), lang: Lang::Zh }, &first),
        async {
            while !log().contains(&"transcribe".to_string()) {
                tokio::time::sleep(Duration::from_millis(1)).await
            }
            let second = TaskCtx::detached();
            let (sep, ()) = tokio::join!(
                r.engine.separate(
                    SeparateRequest {
                        input: "in".into(),
                        out_dir: r.dir.path().into(),
                        lang: Lang::Zh
                    },
                    &second
                ),
                async {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    assert_eq!(
                        log(),
                        ["detect_language", "transcribe"],
                        "the first song still works with the model"
                    );
                    first.cancel.cancel();
                }
            );
            sep
        },
    );
    let (a, b) = tokio::join!(long, other);
    assert!(matches!(a, Err(MlError::Cancelled)));
    b.unwrap();
    assert_eq!(log(), ["detect_language", "transcribe", "cancel", "unload", "separate"]);
}
#[tokio::test]
async fn the_language_model_is_used_if_installed_but_never_fetched() {
    let r = rig(|_, m, p| {
        assert_eq!(m, "detect_language");
        Do::Reply(
            json!({"lang": if p["model"] == "ears" { "ja" } else { "en" }, "confidence": 0.9}),
        )
    });
    let ask = || async {
        (
            r.engine.capabilities().await.detect_language,
            r.engine.detect_language("x".into(), &TaskCtx::detached()).await.unwrap().0,
        )
    };
    assert_eq!(ask().await, (Quality::Basic, Lang::En));
    // Wanted for Cantonese, or if there is nothing else.
    r.engine.configure(kara_core::ModelSettings {
        languages: vec![Lang::Zh, Lang::Yue],
        ..r.settings.clone()
    });
    assert_eq!(r.engine.needs(Work::DetectLanguage).await.missing[0].id, "ears");
    r.engine.configure(r.settings.clone());
    assert!(!r.dir.path().join("ears").exists());
    std::fs::create_dir_all(r.dir.path().join("ears")).unwrap();
    std::fs::write(r.dir.path().join("ears/m"), "x").unwrap();
    assert_eq!(ask().await, (Quality::High, Lang::Ja));
}
#[tokio::test]
async fn nothing_is_downloaded_for_a_task() {
    let r = rig(|_, m, p| {
        assert_eq!((m, p.get("karaoke_model")), ("separate", None));
        let out = std::path::PathBuf::from(p["out_dir"].as_str().unwrap());
        for n in ["i", "v"] {
            std::fs::write(out.join(n), "").unwrap()
        }
        Do::Reply(json!({"files": {"instrumental": out.join("i"), "vocals": out.join("v")}}))
    });
    let ids = |v: &[NeededItem]| v.iter().map(|i| i.id.clone()).collect::<Vec<_>>();
    let gone = |id: &str| std::fs::remove_file(r.dir.path().join(id).join("m")).unwrap();
    let req = SeparateRequest { input: "in".into(), out_dir: r.dir.path().into(), lang: Lang::Zh };
    assert_eq!(
        r.engine.needs(Work::Separate).await,
        Needs { substitute: true, ..Default::default() }
    );
    // Without the optional one it works at once.
    gone("kar");
    let n = r.engine.needs(Work::Separate).await;
    assert_eq!((ids(&n.missing).len(), ids(&n.extra)), (0, vec!["kar".to_string()]));
    r.engine.separate(req.clone(), &TaskCtx::detached()).await.unwrap();
    // Without the main one it says which one is missing, unless there is another for the same task.
    gone("sep");
    let n = r.engine.needs(Work::Separate).await;
    assert_eq!(
        (ids(&n.missing), n.missing[0].bytes, n.substitute),
        (vec!["sep".to_string()], 1.0, false)
    );
    assert!(
        matches!(r.engine.separate(req.clone(), &TaskCtx::detached()).await, Err(MlError::ModelMissing(id)) if id == "sep")
    );
    std::fs::create_dir_all(r.dir.path().join("sep2")).unwrap();
    std::fs::write(r.dir.path().join("sep2/m"), "x").unwrap();
    assert!(r.engine.needs(Work::Separate).await.substitute);
    assert!(
        matches!(
            r.engine.separate(req.clone(), &TaskCtx::detached()).await,
            Err(MlError::ModelMissing(_))
        ),
        "only if the user agrees"
    );
    r.engine.separate(req, &TaskCtx::detached().with_installed_only(true)).await.unwrap();
    assert_eq!(r.engine.capabilities().await.languages, r.settings.languages);
}
#[tokio::test]
async fn permission_is_kept_for_exactly_these_models() {
    let dir = tempfile::tempdir().unwrap();
    let open = || {
        ModelStore::with_manifest(dir.path(), Manifest::parse(r#"{ "models": [{ "id": "a", "tasks": ["f0"], "tier": "max", "family": "x", "files": [{ "path": "m", "url": "https://h/m", "bytes": 1 }] }] }"#, EngineKind::Worker).unwrap())
    };
    open().permit(&["a".into(), PYTHON_ENV.into()]);
    let s = open();
    assert!(s.permitted("a") && s.permitted(PYTHON_ENV) && !s.permitted("b"));
    s.cancel_download("a");
    assert!(!s.permitted("a") && !open().permitted("a") && open().permitted(PYTHON_ENV));
}
#[tokio::test]
async fn backing_vocals_can_be_switched_off() {
    let r = rig(|_, _, p| {
        let out = std::path::PathBuf::from(p["out_dir"].as_str().unwrap());
        for n in ["i.flac", "v.flac"] {
            std::fs::write(out.join(n), "").unwrap()
        }
        Do::Reply(
            json!({"files": {"instrumental": out.join("i.flac"), "vocals": out.join("v.flac"), "lead": null, "backing": null}, "asked": p.get("karaoke_model")}),
        )
    });
    assert!(
        r.engine.capabilities().await.split_backing
            && r.engine.models_for(Lang::Zh).contains(&"kar".to_string())
    );
    r.engine.configure(kara_core::ModelSettings { split_backing: false, ..r.settings.clone() });
    std::fs::remove_file(r.dir.path().join("kar/m")).unwrap();
    let c = r.engine.capabilities().await;
    assert!(
        !c.split_backing
            && !c.notes.iter().any(|n| n.contains("karaoke"))
            && !r.engine.models_for(Lang::Zh).contains(&"kar".to_string())
    );
    // Works without the model file, so it was neither loaded nor downloaded.
    let out = r
        .engine
        .separate(
            SeparateRequest { input: "in".into(), out_dir: r.dir.path().into(), lang: Lang::Zh },
            &TaskCtx::detached(),
        )
        .await
        .unwrap();
    assert!(out.files["lead"] == out.files["vocals"] && !out.files.contains_key("backing"));
}
#[tokio::test]
async fn a_worker_that_waits_for_the_gpu_says_so() {
    let s = Supervisor::new(Arc::new(Fake::new(|_, _, _| Do::Wait)), quick());
    let (ctx, ev) = collecting();
    s.call("x", json!({}), &ctx).await.unwrap();
    assert_eq!(
        *ev.lock().unwrap(),
        [
            TaskEvent::WaitingForGpu { needed_mb: 5000, free_mb: 300, smaller: false },
            TaskEvent::WaitingForGpu { needed_mb: 5000, free_mb: 300, smaller: false },
            TaskEvent::GpuAcquired,
            TaskEvent::Progress { value: 0.5, done: None, total: None }
        ]
    );
}
#[tokio::test]
async fn damaged_packages_are_told_apart_from_failed_tasks() {
    let r =
        rig(|_, m, _| if m == "transcribe" { Do::Fail("environment_broken") } else { Do::Block });
    let e = r
        .engine
        .transcribe(TranscribeRequest { input: "x".into(), lang: Lang::Zh }, &TaskCtx::detached())
        .await
        .unwrap_err();
    assert!(
        matches!(e, MlError::Environment(_)) && e.code() == kara_core::ErrorCode::WorkerUnavailable
    );
    // Not installed by us, so there is nothing to repair.
    assert!(matches!(r.engine.begin_repair().await, Err(MlError::Unsupported(_))));
    let ctx = TaskCtx::new(CancellationToken::new(), |_| {});
    let busy = async {
        while r.fake.log.lock().unwrap().len() < 2 {
            tokio::time::sleep(Duration::from_millis(1)).await
        }
        let b = r.engine.begin_repair().await;
        ctx.cancel.cancel();
        b
    };
    let (_, b) = tokio::join!(r.engine.detect_language("x".into(), &ctx), busy);
    assert!(!b.unwrap(), "a song is being worked on");
}
#[tokio::test]
async fn garbage_results_are_errors_not_panics() {
    let r = rig(|_, _, _| Do::Reply(json!({"segments": "?"})));
    assert!(matches!(
        r.engine
            .transcribe(
                TranscribeRequest { input: "x".into(), lang: Lang::Zh },
                &TaskCtx::detached()
            )
            .await,
        Err(MlError::Worker(_))
    ));
}
