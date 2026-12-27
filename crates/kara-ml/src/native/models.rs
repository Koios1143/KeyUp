//! The three ONNX models of the native engine. Everything here blocks; call it on a blocking
//! thread.

use super::{ctc::Emissions, graph, stft::Stft};
use crate::{MlError, Result};
use ort::{
    AsPointer,
    environment::Environment,
    memory::{AllocationDevice, AllocatorType, MemoryInfo, MemoryType},
    session::{RunOptions, Session},
    value::Tensor,
};
use realfft::num_complex::Complex32;
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, OnceLock},
};
use tokio_util::sync::CancellationToken;

pub(super) fn failed(e: impl std::fmt::Display) -> MlError {
    let s = e.to_string();
    if s.contains("bad allocation") || s.contains("Failed to allocate") {
        MlError::OutOfMemory(s)
    } else {
        MlError::ModelFailed(s)
    }
}

/// ONNX Runtime allows one environment per process, so the first library that loads stays.
fn environment(dylib: &Path) -> Result<&'static Environment> {
    static ENV: OnceLock<Environment> = OnceLock::new();
    static INIT: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = INIT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(e) = ENV.get() {
        return Ok(e);
    }
    let env = ort::init_from(dylib)
        .map_err(failed)?
        .with_name("karaoke")
        .with_telemetry(false)
        .build()
        .map_err(failed)?;
    Ok(ENV.get_or_init(|| env))
}

/// Where sessions get their memory from. The arena that ONNX Runtime uses by default doubles
/// whenever it is too small; this one grows by what is needed. Everything goes back when it and its
/// session are dropped.
struct Arena {
    env: &'static Environment,
    info: MemoryInfo<'static>,
}
impl Arena {
    fn new(env: &'static Environment) -> Result<Self> {
        let info =
            MemoryInfo::new(AllocationDevice::CPU, 0, AllocatorType::Arena, MemoryType::Default)
                .map_err(failed)?;
        let (keys, values, mut cfg) =
            ([c"arena_extend_strategy".as_ptr()], [1usize], std::ptr::null_mut());
        // SAFETY: one key and one value, which live until the call returns; `cfg` is written on
        // success only.
        checked(unsafe {
            (ort::api().CreateArenaCfgV2)(keys.as_ptr(), values.as_ptr(), keys.len(), &mut cfg)
        })?;
        // SAFETY: all three pointers are valid. The environment copies both descriptions and has a
        // lock of its own.
        let r = checked(unsafe {
            (ort::api().CreateAndRegisterAllocator)(env.ptr().cast_mut(), info.ptr(), cfg)
        });
        // SAFETY: made above, and used by nothing any more.
        unsafe { (ort::api().ReleaseArenaCfg)(cfg) };
        r.map(|_| Self { env, info })
    }
}
impl Drop for Arena {
    fn drop(&mut self) {
        // SAFETY: the environment lives as long as the process. A session that still uses the arena
        // shares it.
        if let Err(e) = checked(unsafe {
            (ort::api().UnregisterAllocator)(self.env.ptr().cast_mut(), self.info.ptr())
        }) {
            tracing::warn!(error = %e, "ONNX Runtime keeps its memory")
        }
    }
}
fn checked(status: ort::sys::OrtStatusPtr) -> Result<()> {
    if status.0.is_null() {
        return Ok(());
    }
    // SAFETY: a status that is not null is a valid one; its text is copied before it is released,
    // once.
    unsafe {
        let text = std::ffi::CStr::from_ptr((ort::api().GetErrorMessage)(status.0))
            .to_string_lossy()
            .into_owned();
        (ort::api().ReleaseStatus)(status.0);
        Err(failed(text))
    }
}

/// A model in memory. The order of the fields matters: the session goes first.
pub(super) struct Loaded {
    pub session: Session,
    _arena: Option<Arena>,
}

/// How a model gets into memory.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum From {
    File,
    /// See [`graph::in_parts`].
    Parts,
    /// This graph, whose weights are in the file.
    Graph(&'static [u8]),
}

pub(super) fn load(dylib: &Path, model: &Path, threads: usize, from: From) -> Result<Loaded> {
    let env = environment(dylib)?;
    // Another engine in this process may have one already, which only tests do.
    let arena = Arena::new(env).inspect_err(|e| tracing::debug!(error = %e, "default arena")).ok();
    let builder = || {
        let b = Session::builder(env)
            .map_err(failed)?
            .with_intra_threads(threads.max(1))
            .map_err(failed)?
            // Spinning threads would keep every core busy between chunks.
            .with_intra_op_spinning(false)
            .map_err(failed)?
            .with_inter_op_spinning(false)
            .map_err(failed)?
            // The plan for sequential execution reserves a buffer from its first use to its last,
            // often from the first layer to the last: 4.5 GB for separation, of which 0.7 GB are in
            // use. There is no switch for that, but the plan for parallel execution has no such
            // buffers. With one thread it would fall back to the other.
            .with_parallel_execution(true)
            .map_err(failed)?
            .with_inter_threads(2)
            .map_err(failed)?
            // One more block of memory for the whole run, next to all others.
            .with_memory_pattern(false)
            .map_err(failed)?;
        if arena.is_some() { b.with_env_allocators().map_err(failed) } else { Ok(b) }
    };
    let folder = model.parent().and_then(Path::to_str);
    let beside = |g: &[u8], folder: &str| {
        builder()?
            .with_config_entry("session.model_external_initializers_file_folder_path", folder)
            .map_err(failed)?
            .commit_from_memory(g)
            .map_err(failed)
    };
    if let From::Graph(g) = from {
        return Ok(Loaded {
            session: beside(
                g,
                folder.ok_or_else(|| {
                    failed("the folder of the models has a name that is not text")
                })?,
            )?,
            _arena: arena,
        });
    }
    if from == From::Parts
        && let Some(folder) = folder
    {
        let r = graph::in_parts(model)
            .map_err(failed)
            .and_then(|g| g.ok_or_else(|| failed("not built as expected")))
            .and_then(|g| beside(&g, folder));
        match r {
            Ok(session) => return Ok(Loaded { session, _arena: arena }),
            Err(e @ MlError::OutOfMemory(_)) => return Err(e),
            Err(e) => tracing::warn!(error = %e, "this model needs more memory than it should"),
        }
    }
    let session = builder()?.commit_from_file(model).map_err(failed)?;
    Ok(Loaded { session, _arena: arena })
}

/// Runs `f` with options that `cancel` terminates in the middle of an inference.
fn cancellable<T>(
    rt: &tokio::runtime::Handle,
    cancel: &CancellationToken,
    f: impl FnOnce(&RunOptions) -> Result<T>,
) -> Result<T> {
    if cancel.is_cancelled() {
        return Err(MlError::Cancelled);
    }
    let opts = Arc::new(RunOptions::new().map_err(failed)?);
    let (o, c) = (opts.clone(), cancel.clone());
    let watch = rt.spawn(async move {
        c.cancelled().await;
        let _ = o.terminate();
    });
    let r = f(&opts);
    watch.abort();
    if cancel.is_cancelled() { Err(MlError::Cancelled) } else { r }
}

// ---- separation ----

pub(super) const SEP_RATE: u32 = 44_100;
const SEGMENT: usize = 352_800;
const FRAMES: usize = 801;
const BINS: usize = 1025;

/// Adds overlapping segments of one stereo signal. Raised cosine at both ends; the first and last
/// segment keep their outer edge.
struct Joined {
    out: Vec<f32>,
    weight: Vec<f32>,
    fade: usize,
    segment: usize,
    count: usize,
}
impl Joined {
    fn new(len: usize, segment: usize, overlap: f32) -> Self {
        let fade = ((segment as f32 * overlap.clamp(0.02, 0.5)) as usize).max(1);
        let count = if len <= segment { 1 } else { (len - segment).div_ceil(segment - fade) + 1 };
        Self { out: vec![0.0; len * 2], weight: vec![0.0; len], fade, segment, count }
    }
    fn start(&self, i: usize) -> usize {
        i * (self.segment - self.fade)
    }
    fn add(&mut self, i: usize, ch: usize, y: &[f32]) {
        let (start, fade) = (self.start(i), self.fade);
        let ramp = |d: usize| {
            if d >= fade {
                1.0
            } else {
                0.5 - 0.5 * (std::f32::consts::PI * (d as f32 + 0.5) / fade as f32).cos()
            }
        };
        for (j, v) in y.iter().enumerate().take(self.weight.len().saturating_sub(start)) {
            let w = (if i == 0 { 1.0 } else { ramp(j) })
                * (if i + 1 == self.count { 1.0 } else { ramp(self.segment - 1 - j) });
            self.out[(start + j) * 2 + ch] += v * w;
            if ch == 0 {
                self.weight[start + j] += w
            }
        }
    }
    fn finish(mut self) -> Result<Vec<f32>> {
        for (f, w) in self.out.chunks_exact_mut(2).zip(&self.weight) {
            let g = 1.0 / w.max(1e-6);
            f[0] *= g;
            f[1] *= g
        }
        if self.out.iter().any(|v| !v.is_finite()) {
            return Err(MlError::ModelFailed("separation produced invalid samples".into()));
        }
        Ok(self.out)
    }
}

/// HT-Demucs takes the waveform: 7.8 s of both channels, one after the other.
const DEMUCS: usize = 343_980;
/// Vocals of an interleaved stereo mix by HT-Demucs, about three times as fast as [`separate`] and
/// less clean.
pub(super) fn separate_fast(
    s: &mut Session,
    mix: &[f32],
    overlap: f32,
    rt: &tokio::runtime::Handle,
    cancel: &CancellationToken,
    progress: &dyn Fn(usize, usize),
) -> Result<Vec<f32>> {
    let mut all = Joined::new(mix.len() / 2, DEMUCS, overlap);
    for i in 0..all.count {
        progress(i, all.count);
        let start = all.start(i);
        let input: Vec<f32> = (0..2 * DEMUCS)
            .map(|p| mix.get((start + p % DEMUCS) * 2 + p / DEMUCS).copied().unwrap_or(0.0))
            .collect();
        // The network normalises by the level, which silence does not have.
        if input.iter().all(|v| v.abs() < 1e-5) {
            for ch in 0..2 {
                all.add(i, ch, &input[ch * DEMUCS..][..DEMUCS])
            }
            continue;
        }
        let tensor = Tensor::from_array(([1i64, 2, DEMUCS as i64], input)).map_err(failed)?;
        let voice = cancellable(rt, cancel, |o| {
            let r = s.run_with_options(ort::inputs!["mix" => tensor], o).map_err(failed)?;
            let (shape, data) = r["stems"].try_extract_tensor::<f32>().map_err(failed)?;
            // Drums, bass, other, vocals.
            if data.len() != 4 * 2 * DEMUCS {
                return Err(failed(format!("unexpected output shape {shape:?}")));
            }
            Ok(data[3 * 2 * DEMUCS..].to_vec())
        })?;
        for ch in 0..2 {
            all.add(i, ch, &voice[ch * DEMUCS..][..DEMUCS])
        }
    }
    progress(all.count, all.count);
    all.finish()
}

/// Vocals of an interleaved stereo mix. `overlap` is the shared part of neighbouring segments,
/// 0–0.5.
pub(super) fn separate(
    s: &mut Session,
    mix: &[f32],
    overlap: f32,
    rt: &tokio::runtime::Handle,
    cancel: &CancellationToken,
    progress: &dyn Fn(usize, usize),
) -> Result<Vec<f32>> {
    let stft = Stft::new(2048, 441);
    let len = mix.len() / 2;
    let mut all = Joined::new(len, SEGMENT, overlap);
    for i in 0..all.count {
        progress(i, all.count);
        let start = all.start(i);
        let mut input = vec![0.0f32; 2 * BINS * FRAMES * 2];
        for ch in 0..2 {
            let x: Vec<f32> = (0..SEGMENT)
                .map(|j| mix.get((start + j) * 2 + ch).copied().unwrap_or(0.0))
                .collect();
            stft.forward(&x, |k, t, v| {
                let p = ((ch * BINS + k) * FRAMES + t) * 2;
                input[p] = v.re;
                input[p + 1] = v.im
            });
        }
        let tensor = Tensor::from_array(([1i64, 2, BINS as i64, FRAMES as i64, 2], input))
            .map_err(failed)?;
        let spec = cancellable(rt, cancel, |o| {
            let r = s.run_with_options(ort::inputs!["stft" => tensor], o).map_err(failed)?;
            let (shape, data) = r["vocals_stft"].try_extract_tensor::<f32>().map_err(failed)?;
            if data.len() != 2 * BINS * FRAMES * 2 {
                return Err(failed(format!("unexpected output shape {shape:?}")));
            }
            Ok(data.to_vec())
        })?;
        for ch in 0..2 {
            let y = stft.inverse(SEGMENT, |k, t| {
                let p = ((ch * BINS + k) * FRAMES + t) * 2;
                Complex32::new(spec[p], spec[p + 1])
            });
            all.add(i, ch, &y);
        }
    }
    progress(all.count, all.count);
    all.finish()
}

/// The lead voice out of all vocals, by the network of `karaoke_split.onnx`: per frame and bin left
/// and right, each as a complex number, to a mask of the same shape.
///
/// `rest` is the instruments, for rough vocals: with those alone it takes parts of the lead for
/// backing. Half of the instruments in the input prevents that, and the lead is then at most what
/// the vocals have.
pub(super) fn lead(
    s: &mut Session,
    vocals: &[f32],
    rest: Option<&[f32]>,
    overlap: f32,
    rt: &tokio::runtime::Handle,
    cancel: &CancellationToken,
    progress: &dyn Fn(usize, usize),
) -> Result<Vec<f32>> {
    // 11.6 s. With eight seconds it loses the lead more often.
    const FRAMES: usize = 1001;
    const SEGMENT: usize = 512_000;
    let stft = Stft::new(2048, 512);
    let mut all = Joined::new(vocals.len() / 2, SEGMENT, overlap);
    for i in 0..all.count {
        progress(i, all.count);
        let start = all.start(i);
        let mut parts: [Vec<f32>; 2] = std::array::from_fn(|ch| {
            (0..SEGMENT).map(|j| vocals.get((start + j) * 2 + ch).copied().unwrap_or(0.0)).collect()
        });
        // Nobody sings.
        if parts.iter().flatten().all(|v| v.abs() < 1e-4) {
            for (ch, p) in parts.iter().enumerate() {
                all.add(i, ch, p)
            }
            continue;
        }
        let mut spec = vec![0.0f32; FRAMES * BINS * 4];
        let fill = |spec: &mut [f32], parts: &[Vec<f32>; 2]| {
            for (ch, p) in parts.iter().enumerate() {
                stft.forward(p, |k, t, v| {
                    let p = (t * BINS + k) * 4 + ch * 2;
                    spec[p] = v.re;
                    spec[p + 1] = v.im
                })
            }
        };
        let voice = rest.map(|_| {
            let mut v = spec.clone();
            fill(&mut v, &parts);
            v
        });
        if let Some(rest) = rest {
            for (ch, p) in parts.iter_mut().enumerate() {
                for (j, x) in p.iter_mut().enumerate() {
                    *x += 0.5 * rest.get((start + j) * 2 + ch).copied().unwrap_or(0.0)
                }
            }
        }
        fill(&mut spec, &parts);
        let tensor = Tensor::from_array(([1i64, FRAMES as i64, BINS as i64 * 4], spec.clone()))
            .map_err(failed)?;
        let mask = cancellable(rt, cancel, |o| {
            let r = s.run_with_options(ort::inputs!["spectrum" => tensor], o).map_err(failed)?;
            let (shape, data) = r["mask"].try_extract_tensor::<f32>().map_err(failed)?;
            if data.len() != spec.len() {
                return Err(failed(format!("unexpected output shape {shape:?}")));
            }
            Ok(data.to_vec())
        })?;
        for ch in 0..2 {
            let y = stft.inverse(SEGMENT, |k, t| {
                if k == 0 {
                    return Complex32::default();
                }
                let p = (t * BINS + k) * 4 + ch * 2;
                let y = Complex32::new(spec[p], spec[p + 1]) * Complex32::new(mask[p], mask[p + 1]);
                voice.as_ref().map_or(y, |v| {
                    let v = Complex32::new(v[p], v[p + 1]);
                    v * (y.norm() / (v.norm() + 1e-8)).min(1.0)
                })
            });
            all.add(i, ch, &y);
        }
    }
    progress(all.count, all.count);
    all.finish()
}

// ---- f0 ----

pub(super) const F0_HOP: usize = 256;

/// Reads an output that is `f32` or `f64`; SwiftF0 has both.
fn floats(v: &ort::value::DynValue) -> Result<Vec<f32>> {
    if let Ok((_, d)) = v.try_extract_tensor::<f32>() {
        return Ok(d.to_vec());
    }
    let (_, d) = v.try_extract_tensor::<f64>().map_err(failed)?;
    Ok(d.iter().map(|v| *v as f32).collect())
}

/// SwiftF0 on 16 kHz mono: per 16 ms frame `(Hz, confidence)`. Windows as in the reference
/// implementation.
pub(super) fn swift_f0(
    s: &mut Session,
    x: &[f32],
    cancel: &CancellationToken,
) -> Result<Vec<(f32, f32)>> {
    const WINDOW: usize = 1875;
    const LEFT: usize = 11;
    const AHEAD: usize = 10;
    let n = x.len() / F0_HOP;
    let mut out = Vec::with_capacity(n);
    for start in (0..n).step_by(WINDOW) {
        if cancel.is_cancelled() {
            return Err(MlError::Cancelled);
        }
        let end = (start + WINDOW).min(n);
        let left = start.saturating_sub(LEFT);
        let to = if end < n { ((end + AHEAD) * F0_HOP).min(x.len()) } else { x.len() };
        let audio = x[left * F0_HOP..to].to_vec();
        let scalar = |v: f32| Tensor::from_array((Vec::<i64>::new(), vec![v])).map_err(failed);
        let audio = Tensor::from_array(([1i64, audio.len() as i64], audio)).map_err(failed)?;
        let r = s
            .run(ort::inputs!["audio" => audio, "fmin" => scalar(60.0)?, "fmax" => scalar(1500.0)?])
            .map_err(failed)?;
        let (hz, conf) = (floats(&r["pitch"])?, floats(&r["confidence"])?);
        for f in start..end {
            let i = f - left;
            let (Some(h), Some(c)) = (hz.get(i), conf.get(i)) else {
                return Err(failed("f0 model returned too few frames"));
            };
            // The model answers digital silence with random pitches.
            let silent = x[f * F0_HOP..(f + 1) * F0_HOP].iter().all(|v| v.abs() < 1e-3);
            out.push((*h, if silent { 0.0 } else { *c }));
        }
    }
    Ok(out)
}

// ---- CTC ----

pub(super) struct Vocab {
    chars: Vec<Option<char>>,
    ids: HashMap<char, usize>,
    space: Option<usize>,
}
impl Vocab {
    /// `<symbol> <id>` per line; ids 0–3 are special and 0 is blank.
    pub(super) fn parse(text: &str) -> Result<Self> {
        let mut chars = Vec::new();
        for (i, l) in text.lines().enumerate() {
            let (sym, id) = l.rsplit_once(' ').ok_or_else(|| failed("tokens.txt is malformed"))?;
            if id.parse() != Ok(i) {
                return Err(failed("tokens.txt is out of order"));
            }
            let mut it = sym.chars();
            chars.push(match (it.next(), it.next()) {
                (Some(c), None) => Some(c),
                _ => None,
            });
        }
        let ids: HashMap<char, usize> =
            chars.iter().enumerate().filter_map(|(i, c)| c.map(|c| (c, i))).collect();
        Ok(Self { space: ids.get(&' ').copied(), ids, chars })
    }
}

/// Frame-wise probabilities for 16 kHz mono vocals, keeping only the columns of `symbols`.
/// `variant` maps a character to an equivalent spelling, e.g. traditional to simplified.
#[allow(clippy::too_many_arguments)]
pub(super) fn emissions(
    s: &mut Session,
    vocab: &Vocab,
    x: &[f32],
    symbols: impl Iterator<Item = char>,
    variant: &dyn Fn(char) -> char,
    rt: &tokio::runtime::Handle,
    cancel: &CancellationToken,
    progress: impl Fn(usize, usize),
) -> Result<Emissions> {
    const HOP: usize = 320; // 20 ms
    const BODY: usize = 28 * 50; // frames per window
    const EDGE: usize = 50; // context on each side, thrown away
    let mut em = Emissions { start_ms: 12.5, hop_ms: 20.0, ..Default::default() };
    let mut cols: Vec<Vec<usize>> = Vec::new();
    for c in symbols {
        if em.columns.contains_key(&c) {
            continue;
        }
        let mut ids: Vec<usize> = [c, variant(c)]
            .iter()
            .flat_map(|c| [*c, c.to_uppercase().next().unwrap_or(*c)])
            .filter_map(|c| vocab.ids.get(&c).copied())
            .collect();
        ids.sort_unstable();
        ids.dedup();
        if !ids.is_empty() {
            em.columns.insert(c, cols.len());
            cols.push(ids)
        }
    }
    let total = x.len() / HOP;
    let windows = total.div_ceil(BODY);
    for (w, start) in (0..total).step_by(BODY).enumerate() {
        progress(w, windows);
        let end = (start + BODY).min(total);
        let from = start.saturating_sub(EDGE);
        let mut part = x[from * HOP..((end + EDGE) * HOP + 80).min(x.len())].to_vec();
        part.resize(part.len().max(1600), 0.0);
        let n = part.len() as f32;
        let mean = part.iter().sum::<f32>() / n;
        let var = part.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / n;
        // A silent window would otherwise be amplified into noise.
        let silent = var < 1e-7;
        let scale = 1.0 / (var + 1e-5).sqrt();
        for v in &mut part {
            *v = (*v - mean) * scale
        }
        let tensor = Tensor::from_array(([1i64, part.len() as i64], part)).map_err(failed)?;
        cancellable(rt, cancel, |o| {
            let r = s.run_with_options(ort::inputs!["x" => tensor], o).map_err(failed)?;
            let (shape, logits) = r["logits"].try_extract_tensor::<f32>().map_err(failed)?;
            let (frames, size) = match shape[..] {
                [1, f, v] if v as usize == vocab.chars.len() => (f as usize, v as usize),
                _ => return Err(failed(format!("unexpected logits shape {shape:?}"))),
            };
            for f in start..end {
                let i = f - from;
                if silent || i >= frames {
                    em.blank.push(-0.01);
                    em.other.push(-8.0);
                    em.data.extend(std::iter::repeat_n(-12.0, cols.len()));
                    em.greedy.push(None);
                    continue;
                }
                let row = &logits[i * size..(i + 1) * size];
                let max = row.iter().copied().fold(f32::MIN, f32::max);
                let norm = max + row.iter().map(|v| (v - max).exp()).sum::<f32>().ln();
                // Ids 0–3 are special symbols. A space separates words, which is silence for
                // alignment.
                let quiet = row[..4]
                    .iter()
                    .copied()
                    .chain(vocab.space.map(|s| row[s]))
                    .map(|v| (v - norm).exp())
                    .sum::<f32>();
                let best = (4..size)
                    .filter(|i| Some(*i) != vocab.space)
                    .max_by(|a, b| row[*a].total_cmp(&row[*b]))
                    .unwrap_or(4);
                let other = row[best] - norm;
                em.blank.push(quiet.max(1e-9).ln());
                em.other.push(other);
                em.data.extend(
                    cols.iter()
                        .map(|ids| ids.iter().map(|&i| row[i] - norm).fold(f32::MIN, f32::max)),
                );
                em.greedy.push(if other > quiet.max(1e-9).ln() {
                    vocab.chars[best]
                } else if vocab.space.is_some_and(|s| row[s] - norm > -0.7) {
                    Some(' ')
                } else {
                    None
                });
            }
            Ok(())
        })?;
    }
    progress(windows, windows);
    Ok(em)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_vocabulary() {
        let v = Vocab::parse("<s> 0\n<pad> 1\n</s> 2\n<unk> 3\n  4\n歌 5\n").unwrap();
        assert_eq!((v.space, v.ids[&'歌'], v.chars[0]), (Some(4), 5, None));
        assert!(Vocab::parse("a 1\n").is_err());
    }
}
