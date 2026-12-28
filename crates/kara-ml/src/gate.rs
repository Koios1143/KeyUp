//! One GPU task at a time, started only when enough VRAM is free.
//! Never touches other processes: when they hold the memory, tasks wait.

use crate::{MlError, Result, TaskCtx, TaskEvent};
use async_trait::async_trait;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Duration,
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};

/// `(total_mb, free_mb)` of the GPU used for ML, `None` without one.
#[async_trait]
pub trait VramProbe: Send + Sync {
    async fn vram(&self) -> Option<(u32, u32)>;
}

pub struct SystemVram;
#[async_trait]
impl VramProbe for SystemVram {
    // CUDA orders by speed and nvidia-smi by bus, so with several GPUs assume the largest is used.
    async fn vram(&self) -> Option<(u32, u32)> {
        crate::hardware::query_gpus()
            .await
            .into_iter()
            .max_by_key(|g| g.vram_total_mb)
            .map(|g| (g.vram_total_mb, g.vram_free_mb))
    }
}

#[derive(Debug, Clone)]
pub struct GateConfig {
    /// Start as soon as this much is free, whatever the model asks for. `None` follows the model.
    /// From `ModelSettings::start_vram_mb`.
    pub start_mb: Option<u32>,
    /// `false`: fail at once with `OutOfMemory` so that a CPU engine can take over.
    pub wait: bool,
    pub poll: Duration,
    /// `None` waits forever.
    pub max_wait: Option<Duration>,
}
impl Default for GateConfig {
    fn default() -> Self {
        Self { start_mb: None, wait: true, poll: Duration::from_secs(4), max_wait: None }
    }
}

#[derive(Clone)]
pub struct GpuGate {
    sem: Arc<Semaphore>,
    /** Tasks that wait for their turn. */
    queue: Arc<watch::Sender<u32>>,
    probe: Arc<dyn VramProbe>,
    cfg: Arc<Mutex<GateConfig>>,
    /** The GPU answered once. */
    seen: Arc<AtomicBool>,
}

/// Readings of the free VRAM that may fail one after another, about a minute.
const MISSES: u32 = 15;

/// Holds the GPU until dropped.
#[derive(Debug)]
pub struct GpuPermit {
    _permit: OwnedSemaphorePermit,
}

impl GpuGate {
    pub fn new(cfg: GateConfig) -> Self {
        Self::with_probe(cfg, Arc::new(SystemVram))
    }
    pub fn with_probe(cfg: GateConfig, probe: Arc<dyn VramProbe>) -> Self {
        Self {
            sem: Arc::new(Semaphore::new(1)),
            queue: Arc::new(watch::channel(0).0),
            probe,
            cfg: Arc::new(Mutex::new(cfg)),
            seen: Default::default(),
        }
    }
    pub fn configure(&self, cfg: GateConfig) {
        *self.cfg.lock().unwrap_or_else(|e| e.into_inner()) = cfg
    }
    pub fn config(&self) -> GateConfig {
        self.cfg.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub async fn vram(&self) -> Option<(u32, u32)> {
        let v = self.probe.vram().await;
        if v.is_some() {
            self.seen.store(true, Relaxed)
        }
        v
    }

    /// The GPU if it is free right now. For small work that can use the CPU instead of waiting, so
    /// a low limit set by the user does not squeeze it in.
    pub async fn try_acquire(&self, model_mb: u32) -> Option<GpuPermit> {
        let permit = self.sem.clone().try_acquire_owned().ok()?;
        let (total, free) = self.vram().await?;
        (free >= model_mb.max(needed(model_mb, &self.config(), total)))
            .then_some(GpuPermit { _permit: permit })
    }

    /// Returns when a task waits for the GPU. Whoever keeps a model there just in case should then
    /// leave.
    pub async fn wanted(&self) {
        let mut q = self.queue.subscribe();
        let _ = q.wait_for(|n| *n > 0).await;
    }

    /// Waits for the turn, then for `model_mb` of free VRAM. `own_mb` is what our own worker
    /// already holds and will reuse or release itself, so it counts as free.
    pub async fn acquire(&self, model_mb: u32, own_mb: u32, ctx: &TaskCtx) -> Result<GpuPermit> {
        self.turn(ctx).await?.room(model_mb, own_mb, ctx).await
    }

    /// Waits until no other task of ours uses the GPU. Only then may a loaded model be replaced.
    pub async fn turn(&self, ctx: &TaskCtx) -> Result<GpuTurn> {
        struct Queued<'a>(&'a watch::Sender<u32>);
        impl Drop for Queued<'_> {
            fn drop(&mut self) {
                self.0.send_modify(|n| *n -= 1)
            }
        }
        self.queue.send_modify(|n| *n += 1);
        let queued = Queued(&self.queue);
        let permit = tokio::select! {
            biased;
            _ = ctx.cancel.cancelled() => return Err(MlError::Cancelled),
            p = self.sem.clone().acquire_owned() => p.map_err(|_| MlError::Internal("gpu gate closed".into()))?,
        };
        drop(queued);
        Ok(GpuTurn { gate: self.clone(), permit, smaller: false })
    }
}

/// See [`GpuGate::turn`].
pub struct GpuTurn {
    gate: GpuGate,
    permit: OwnedSemaphorePermit,
    /** Passed on with [`TaskEvent::WaitingForGpu`]. */
    pub smaller: bool,
}
impl GpuTurn {
    /// The second half of [`GpuGate::acquire`].
    pub async fn room(self, model_mb: u32, own_mb: u32, ctx: &TaskCtx) -> Result<GpuPermit> {
        let Self { gate, permit, smaller } = self;
        let started = tokio::time::Instant::now();
        let mut waited = false;
        let mut missed = 0;
        loop {
            // Read every round so that a settings change takes effect while waiting.
            let cfg = gate.config();
            let Some((total, free)) = gate.vram().await else {
                // The driver answers late or not at all now and then. A GPU that never answered is
                // not there.
                missed += 1;
                if !gate.seen.load(Relaxed) || missed > if cfg.wait { MISSES } else { 2 } {
                    return Err(MlError::OutOfMemory("no usable GPU".into()));
                }
                tokio::select! { _ = ctx.cancel.cancelled() => return Err(MlError::Cancelled), _ = tokio::time::sleep(cfg.poll) => {} }
                continue;
            };
            missed = 0;
            if model_mb > total {
                return Err(MlError::OutOfMemory(format!(
                    "model needs {model_mb} MB, the GPU has {total} MB"
                )));
            }
            let needed = needed(model_mb, &cfg, total);
            let available = free.saturating_add(own_mb).min(total);
            if available >= needed {
                if waited {
                    ctx.emit(TaskEvent::GpuAcquired)
                }
                return Ok(GpuPermit { _permit: permit });
            }
            if !cfg.wait {
                return Err(MlError::OutOfMemory(format!(
                    "{available} MB free, {needed} MB needed"
                )));
            }
            if cfg.max_wait.is_some_and(|m| started.elapsed() >= m) {
                return Err(MlError::OutOfMemory(format!(
                    "waited {} s, {available} of {needed} MB free",
                    started.elapsed().as_secs()
                )));
            }
            if !waited {
                tracing::info!(needed, available, "waiting for VRAM")
            }
            waited = true;
            // Other models do not change a limit set by the user.
            ctx.emit(TaskEvent::WaitingForGpu {
                needed_mb: needed,
                free_mb: available,
                smaller: smaller && cfg.start_mb.is_none(),
            });
            tokio::select! { _ = ctx.cancel.cancelled() => return Err(MlError::Cancelled), _ = tokio::time::sleep(cfg.poll) => {} }
        }
    }
}

/// A threshold above what the desktop leaves free on this card would wait forever.
fn needed(model_mb: u32, cfg: &GateConfig, total: u32) -> u32 {
    cfg.start_mb.map_or(model_mb, |mb| mb.min(total * 85 / 100))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use tokio_util::sync::CancellationToken;

    struct Fake(AtomicU32);
    #[async_trait]
    impl VramProbe for Fake {
        async fn vram(&self) -> Option<(u32, u32)> {
            Some((12000, self.0.load(Ordering::SeqCst)))
        }
    }
    struct NoGpu;
    #[async_trait]
    impl VramProbe for NoGpu {
        async fn vram(&self) -> Option<(u32, u32)> {
            None
        }
    }

    fn cfg(wait: bool) -> GateConfig {
        GateConfig { start_mb: Some(6500), wait, poll: Duration::from_millis(5), max_wait: None }
    }
    fn recording() -> (TaskCtx, Arc<Mutex<Vec<TaskEvent>>>) {
        let ev = Arc::new(Mutex::new(vec![]));
        let e = ev.clone();
        (TaskCtx::new(CancellationToken::new(), move |x| e.lock().unwrap().push(x)), ev)
    }

    #[tokio::test]
    async fn waits_until_memory_is_free() {
        let probe = Arc::new(Fake(AtomicU32::new(600)));
        let gate = GpuGate::with_probe(cfg(true), probe.clone());
        let (ctx, ev) = recording();
        let h = tokio::spawn(async move { gate.acquire(4000, 0, &ctx).await.map(|_| ()) });
        tokio::time::sleep(Duration::from_millis(40)).await;
        assert!(!h.is_finished());
        probe.0.store(9000, Ordering::SeqCst);
        h.await.unwrap().unwrap();
        let ev = ev.lock().unwrap();
        assert_eq!(
            ev[0],
            TaskEvent::WaitingForGpu { needed_mb: 6500, free_mb: 600, smaller: false }
        );
        assert_eq!(ev.last(), Some(&TaskEvent::GpuAcquired));
    }
    #[tokio::test]
    async fn fails_fast_when_waiting_is_off_or_impossible() {
        let gate = GpuGate::with_probe(cfg(false), Arc::new(Fake(AtomicU32::new(600))));
        assert!(matches!(
            gate.acquire(1, 0, &TaskCtx::detached()).await,
            Err(MlError::OutOfMemory(_))
        ));
        assert!(
            gate.acquire(1, 6000, &TaskCtx::detached()).await.is_ok(),
            "memory held by our own worker counts"
        );
        let gate = GpuGate::with_probe(cfg(true), Arc::new(Fake(AtomicU32::new(12000))));
        assert!(matches!(
            gate.acquire(20000, 0, &TaskCtx::detached()).await,
            Err(MlError::OutOfMemory(_))
        ));
        assert!(
            GpuGate::with_probe(cfg(true), Arc::new(NoGpu))
                .acquire(1, 0, &TaskCtx::detached())
                .await
                .is_err()
        );
    }
    /// nvidia-smi times out now and then, above all while a game loads.
    #[tokio::test]
    async fn a_missed_reading_does_not_end_the_wait() {
        struct Flaky(AtomicU32, u32);
        #[async_trait]
        impl VramProbe for Flaky {
            async fn vram(&self) -> Option<(u32, u32)> {
                let n = self.0.fetch_add(1, Ordering::SeqCst);
                match n {
                    0 => Some((12000, 600)),
                    _ if n <= self.1 => None,
                    _ => Some((12000, 9000)),
                }
            }
        }
        let gate = GpuGate::with_probe(cfg(true), Arc::new(Flaky(AtomicU32::new(0), 4)));
        gate.acquire(4000, 0, &TaskCtx::detached()).await.unwrap();
        // A card that is gone for good is an error in the end.
        let gate = GpuGate::with_probe(cfg(true), Arc::new(Flaky(AtomicU32::new(0), u32::MAX)));
        assert!(matches!(
            gate.acquire(4000, 0, &TaskCtx::detached()).await,
            Err(MlError::OutOfMemory(_))
        ));
    }
    /// A limit below what the model asks for used to be ignored, so an 8 GB card could wait
    /// forever.
    #[tokio::test]
    async fn the_user_decides_when_to_start() {
        let at = |start_mb, free| {
            GpuGate::with_probe(
                GateConfig { start_mb, max_wait: Some(Duration::ZERO), ..cfg(true) },
                Arc::new(Fake(AtomicU32::new(free))),
            )
        };
        let ctx = TaskCtx::detached();
        assert!(at(None, 4000).acquire(5000, 0, &ctx).await.is_err());
        assert!(at(None, 5000).acquire(5000, 0, &ctx).await.is_ok());
        assert!(at(Some(1000), 1000).acquire(5000, 0, &ctx).await.is_ok());
        assert!(at(Some(1000), 900).acquire(5000, 0, &ctx).await.is_err());
        assert!(at(Some(8000), 7000).acquire(5000, 0, &ctx).await.is_err());
        // Work that can use the CPU is not pressed into a full card.
        assert!(at(Some(1000), 1500).try_acquire(2000).await.is_none());
    }
    #[tokio::test]
    async fn small_work_does_not_wait() {
        let probe = Arc::new(Fake(AtomicU32::new(6000)));
        let gate = GpuGate::with_probe(cfg(true), probe.clone());
        assert!(gate.try_acquire(2000).await.is_none(), "less free than the user wants to keep");
        probe.0.store(9000, Ordering::SeqCst);
        let first = gate.try_acquire(2000).await.unwrap();
        assert!(gate.try_acquire(2000).await.is_none());
        drop(first);
        assert!(gate.try_acquire(2000).await.is_some());
        assert!(GpuGate::with_probe(cfg(true), Arc::new(NoGpu)).try_acquire(1).await.is_none());
    }
    #[tokio::test]
    async fn cancel_releases_the_turn() {
        let probe = Arc::new(Fake(AtomicU32::new(0)));
        let gate = GpuGate::with_probe(cfg(true), probe.clone());
        let (ctx, _) = recording();
        let (g, c) = (gate.clone(), ctx.clone());
        let h = tokio::spawn(async move { g.acquire(1, 0, &c).await.map(|_| ()) });
        tokio::time::sleep(Duration::from_millis(20)).await;
        ctx.cancel.cancel();
        assert!(matches!(h.await.unwrap(), Err(MlError::Cancelled)));
        probe.0.store(12000, Ordering::SeqCst);
        gate.acquire(1, 0, &TaskCtx::detached()).await.unwrap();
    }
    #[tokio::test]
    async fn one_task_at_a_time() {
        let gate = GpuGate::with_probe(cfg(true), Arc::new(Fake(AtomicU32::new(12000))));
        let first = gate.acquire(1, 0, &TaskCtx::detached()).await.unwrap();
        let g = gate.clone();
        let h =
            tokio::spawn(async move { g.acquire(1, 0, &TaskCtx::detached()).await.map(|_| ()) });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!h.is_finished());
        drop(first);
        h.await.unwrap().unwrap();
    }
}
