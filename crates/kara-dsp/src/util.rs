pub fn hz_to_midi(hz: f32) -> f32 {
    69.0 + 12.0 * (hz / 440.0).log2()
}
pub fn midi_to_hz(midi: f32) -> f32 {
    440.0 * ((midi - 69.0) / 12.0).exp2()
}
/// Power (mean square) to dBFS, floored at -120.
pub(crate) fn power_db(p: f32) -> f32 {
    if p > 1e-12 { 10.0 * p.log10() } else { -120.0 }
}
/// 1 at or below `full`, falling linearly to 0 at `zero`.
pub(crate) fn falloff(x: f32, full: f32, zero: f32) -> f32 {
    ((zero - x) / (zero - full)).clamp(0.0, 1.0)
}
pub(crate) fn mean(x: &[f32]) -> f32 {
    if x.is_empty() { 0.0 } else { x.iter().sum::<f32>() / x.len() as f32 }
}
pub(crate) fn std_dev(x: &[f32]) -> f32 {
    let m = mean(x);
    if x.is_empty() {
        0.0
    } else {
        (x.iter().map(|v| (v - m) * (v - m)).sum::<f32>() / x.len() as f32).sqrt()
    }
}
pub(crate) fn median(x: &[f32]) -> f32 {
    if x.is_empty() {
        return 0.0;
    }
    let mut v = x.to_vec();
    v.sort_by(f32::total_cmp);
    let m = v.len() / 2;
    if v.len() % 2 == 1 { v[m] } else { 0.5 * (v[m - 1] + v[m]) }
}
/// Moving average whose window slides inwards at the edges instead of shrinking,
/// so a full vibrato period is always averaged.
pub(crate) fn smooth_box(x: &[f32], width: usize) -> Vec<f32> {
    let n = x.len();
    let w = width.clamp(1, n.max(1));
    let mut prefix = Vec::with_capacity(n + 1);
    let mut acc = 0.0f64;
    prefix.push(0.0);
    for v in x {
        acc += *v as f64;
        prefix.push(acc);
    }
    (0..n)
        .map(|i| {
            let s = i.saturating_sub(w / 2).min(n - w);
            ((prefix[s + w] - prefix[s]) / w as f64) as f32
        })
        .collect()
}
/// Weighted percentile; `v` is (value, weight) and gets sorted.
pub(crate) fn weighted_percentile(v: &mut [(f32, f32)], q: f32) -> f32 {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: f32 = v.iter().map(|x| x.1).sum();
    let mut acc = 0.0;
    for (value, w) in v.iter() {
        acc += w;
        if acc >= q * total {
            return *value;
        }
    }
    v.last().map_or(0.0, |x| x.0)
}
