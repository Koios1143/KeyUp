export type Calibration = { roundTripMs: number; /** 0–1 */ confidence: number };
/**
 * A short frequency sweep for calibration, which speakers and microphones carry well and which has
 * a very sharp autocorrelation.
 */
export function chirp(sr: number): Float32Array {
  const n = Math.round(sr * 0.03);
  return Float32Array.from({ length: n }, (_, i) => {
    const t = i / sr,
      w = Math.sin((Math.PI * i) / n) ** 2;
    return Math.sin(2 * Math.PI * (900 * t + (3000 / 0.03) * t * t * 0.5)) * w * 0.7;
  });
}

/**
 * Estimate round-trip latency from the recorded audio. `rec` starts at context time `from`
 * (seconds), and `clicks` are the context times the test tones were played.
 * Each tone finds its own position of highest correlation, then the median is taken; the fraction
 * that agree with each other is the confidence.
 */
export function calibrate(
  rec: Float32Array,
  from: number,
  sr: number,
  clicks: number[],
  maxMs = 600,
): Calibration {
  const c = chirp(sr),
    step = 2,
    found: number[] = [],
    span = Math.round((maxMs / 1000) * sr);
  let ce = 0;
  for (let i = 0; i < c.length; i += step) ce += c[i] * c[i];
  for (const at of clicks) {
    const s0 = Math.round((at - from) * sr);
    if (s0 < 0 || s0 + span + c.length > rec.length) continue;
    let best = 0,
      where = -1,
      sum = 0;
    for (let d = 0; d < span; d++) {
      let a = 0,
        e = 0;
      for (let i = 0; i < c.length; i += step) {
        const x = rec[s0 + d + i];
        a += x * c[i];
        e += x * x;
      }
      const q = e > 1e-7 ? Math.abs(a) / Math.sqrt(e * ce) : 0;
      sum += q;
      if (q > best) {
        best = q;
        where = d;
      }
    }
    if (best > 0.35 && best > (sum / span) * 3) found.push((where / sr) * 1000);
  }
  if (found.length < 2) return { roundTripMs: 0, confidence: 0 };
  const mid = [...found].sort((a, b) => a - b)[found.length >> 1],
    ok = found.filter((x) => Math.abs(x - mid) < 6);
  return {
    roundTripMs: Math.round((ok.reduce((a, b) => a + b, 0) / ok.length) * 10) / 10,
    confidence: ok.length / clicks.length,
  };
}
