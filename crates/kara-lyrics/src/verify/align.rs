//! Finds which parts of the lyrics were heard, and where.
//!
//! The score is a log-likelihood ratio (nats): matching a rare unit counts for more than
//! matching 我 or "the". Local alignments ("blocks") are chained in song order; each must
//! earn more than chance would give in a search space this large, so two unrelated songs
//! in the same language produce almost nothing.

use super::{
    Cancel,
    units::{HeardUnit, Lexicon, RawUnit},
};

const MISMATCH: f32 = -1.2;
const GAP: f32 = 1.5;
/// Chance that a unit is recognised correctly, assumed for scoring.
const HIT: f32 = 0.7;

/// Match score per unit id.
pub(crate) struct Scoring {
    hit: Vec<f32>,
}

impl Scoring {
    pub(crate) fn new(lex: &Lexicon) -> Self {
        let total: u32 = lex.count.iter().sum();
        // Smoothing keeps a short text from making every unit look rare.
        let hit = lex
            .count
            .iter()
            .map(|&c| {
                (HIT / ((c as f32 + 2.0) / (total as f32 + 2.0 * lex.len() as f32 + 60.0)))
                    .ln()
                    .clamp(1.0, 5.0)
            })
            .collect();
        Self { hit }
    }
    fn pair(&self, lex: &Lexicon, a: usize, b: usize) -> f32 {
        let s = lex.sim(a, b);
        if s == 0.0 { MISMATCH } else { s * self.hit[a].min(self.hit[b]) + (1.0 - s) * MISMATCH }
    }
}

/// Expected position of the lyrics in the audio, from their own timing.
pub(crate) struct Prior {
    /// Plausible offsets, heard − source, in ms.
    pub offsets: Vec<f32>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Block {
    /// `(raw index, heard index)` for every aligned pair, similar or not.
    pub pairs: Vec<(usize, usize)>,
    pub score: f32,
}

/// Nats a block must earn before it counts.
pub(crate) fn entry_cost(n: usize, m: usize) -> f32 {
    ((n.max(1) * m.max(1)) as f32).ln().clamp(8.0, 14.0)
}

/// Best chain of blocks in song order.
pub(crate) fn chain(
    raw: &[RawUnit],
    heard: &[HeardUnit],
    lex: &Lexicon,
    sc: &Scoring,
    prior: Option<&Prior>,
    cancel: &Cancel,
) -> Vec<Block> {
    let (n, m) = (raw.len(), heard.len());
    if n == 0 || m == 0 {
        return Vec::new();
    }
    let cost = entry_cost(n, m);
    const NEG: f32 = -1e9;
    let w = m + 1;
    // Traceback. H: 0 diagonal from block, 1 diagonal from outside, 2 up, 3 left.
    // F: 0 up, 1 left, 2 a block ends here. Packed as H | F << 2.
    let mut tb = vec![0u8; (n + 1) * w];
    let mut h_prev = vec![NEG; w];
    let mut f_prev = vec![0f32; w];
    let mut h = vec![NEG; w];
    let mut f = vec![0f32; w];
    for i in 1..=n {
        if cancel.hit() {
            return Vec::new();
        }
        h[0] = NEG;
        f[0] = 0.0;
        let r = &raw[i - 1];
        for j in 1..=m {
            let u = &heard[j - 1];
            let mut s = sc.pair(lex, r.id, u.id);
            match (prior, r.time) {
                (Some(p), Some(t)) if s > 0.0 && !p.offsets.is_empty() => {
                    let d = u.start_ms as f32 - t;
                    let far = p.offsets.iter().map(|o| (d - o).abs()).fold(f32::MAX, f32::min);
                    if far > 3000.0 {
                        s -= ((far - 3000.0) / 6000.0).min(0.35 * s);
                    }
                }
                _ => s -= 0.05 * (i as f32 / n as f32 - j as f32 / m as f32).abs(),
            }
            let inside = h_prev[j - 1];
            let outside = f_prev[j - 1] - cost;
            let (mut best, mut dir) =
                if inside >= outside { (inside + s, 0u8) } else { (outside + s, 1) };
            if h_prev[j] - GAP > best {
                best = h_prev[j] - GAP;
                dir = 2;
            }
            if h[j - 1] - GAP > best {
                best = h[j - 1] - GAP;
                dir = 3;
            }
            h[j] = best;
            let (mut fb, mut fd) = (f_prev[j], 0u8);
            if f[j - 1] > fb {
                fb = f[j - 1];
                fd = 1;
            }
            if best > fb {
                fb = best;
                fd = 2;
            }
            f[j] = fb;
            tb[i * w + j] = dir | fd << 2;
        }
        std::mem::swap(&mut h, &mut h_prev);
        std::mem::swap(&mut f, &mut f_prev);
    }
    let mut blocks = Vec::new();
    let (mut i, mut j) = (n, m);
    let mut cur: Option<Block> = None;
    while i > 0 && j > 0 {
        let t = tb[i * w + j];
        match &mut cur {
            None => match t >> 2 {
                0 => i -= 1,
                1 => j -= 1,
                _ => cur = Some(Block::default()),
            },
            Some(b) => match t & 3 {
                2 => {
                    b.score -= GAP;
                    i -= 1;
                }
                3 => {
                    b.score -= GAP;
                    j -= 1;
                }
                d => {
                    b.pairs.push((i - 1, j - 1));
                    b.score += sc.pair(lex, raw[i - 1].id, heard[j - 1].id);
                    i -= 1;
                    j -= 1;
                    if d == 1 {
                        b.pairs.reverse();
                        blocks.extend(cur.take());
                    }
                }
            },
        }
    }
    blocks.reverse();
    blocks
}

/// Offsets supported by matching runs of three, whatever their order in the song. Repeated
/// choruses vote for the true offset every time and scatter their wrong pairings.
pub(crate) fn vote_offsets(
    raw: &[RawUnit],
    heard: &[HeardUnit],
    lex: &Lexicon,
    sc: &Scoring,
    cancel: &Cancel,
) -> Prior {
    const BIN: f32 = 500.0;
    let mut votes: std::collections::BTreeMap<i32, f32> = std::collections::BTreeMap::new();
    for i in 0..raw.len().saturating_sub(2) {
        if cancel.hit() {
            break;
        }
        let Some(t) = raw[i].time else { continue };
        for j in 0..heard.len().saturating_sub(2) {
            if (0..3).all(|k| lex.sim(raw[i + k].id, heard[j + k].id) >= 0.75) {
                let v: f32 = (0..3).map(|k| sc.hit[raw[i + k].id]).sum();
                *votes.entry(((heard[j].start_ms as f32 - t) / BIN).round() as i32).or_default() +=
                    v;
            }
        }
    }
    // Neighbouring bins belong together.
    let smooth: Vec<(i32, f32)> = votes
        .iter()
        .map(|(&b, &v)| {
            (b, v + votes.get(&(b - 1)).unwrap_or(&0.0) + votes.get(&(b + 1)).unwrap_or(&0.0))
        })
        .collect();
    let top = smooth.iter().map(|x| x.1).fold(0.0, f32::max);
    let mut offsets: Vec<f32> = Vec::new();
    if top >= 24.0 {
        let mut s = smooth;
        s.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (b, v) in s {
            let o = b as f32 * BIN;
            if v >= top * 0.3 && offsets.iter().all(|x| (x - o).abs() > 2000.0) {
                offsets.push(o);
            }
            if offsets.len() == 6 {
                break;
            }
        }
    }
    Prior { offsets }
}
