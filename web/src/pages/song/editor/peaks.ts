/**
 * Waveform: each bucket stores the minimum and maximum (−127..127), built into multiple levels so
 * that zooming reads only the buckets needed.
 */
// levels[k]: each bucket covers 2^k base buckets, stored as [min, max, …]
export type Peaks = { rate: number; levels: Int8Array[] };
export const PEAK_RATE = 250;
export function compute(
  channels: readonly Float32Array[],
  sampleRate: number,
  rate = PEAK_RATE,
): Peaks {
  const n = channels[0]?.length ?? 0,
    step = sampleRate / rate,
    count = Math.ceil(n / step),
    base = new Int8Array(count * 2);
  let top = 1e-4;
  const lo = new Float32Array(count),
    hi = new Float32Array(count);
  for (let i = 0; i < count; i++) {
    let a = 0,
      b = 0;
    const e = Math.min(n, Math.floor((i + 1) * step));
    for (let k = Math.floor(i * step); k < e; k++)
      for (const c of channels) {
        const v = c[k];
        if (v < a) a = v;
        if (v > b) b = v;
      }
    lo[i] = a;
    hi[i] = b;
    top = Math.max(top, -a, b);
  }
  for (let i = 0; i < count; i++) {
    base[i * 2] = Math.round((lo[i] / top) * 127);
    base[i * 2 + 1] = Math.round((hi[i] / top) * 127);
  }
  return { rate, levels: pyramid(base) };
}
export function pyramid(base: Int8Array): Int8Array[] {
  const out = [base];
  while (out.at(-1)!.length > 1024) {
    const p = out.at(-1)!,
      n = p.length / 2,
      q = new Int8Array(Math.ceil(n / 2) * 2);
    for (let i = 0; i < n; i += 2) {
      const j = i + 1 < n ? i + 1 : i;
      q[i] = Math.min(p[i * 2], p[j * 2]);
      q[i + 1] = Math.max(p[i * 2 + 1], p[j * 2 + 1]);
    }
    out.push(q);
  }
  return out;
}
/** When there is no track to decode, use the volume in f0.json instead. */
export function fromRms(rms: readonly number[], hop: number): Peaks {
  const b = new Int8Array(rms.length * 2);
  rms.forEach((d, i) => {
    const v = Math.round(127 * Math.min(1, 10 ** ((d + 6) / 28)));
    b[i * 2] = -v;
    b[i * 2 + 1] = v;
  });
  return { rate: 1000 / hop, levels: pyramid(b) };
}
/** [min, max] (−1..1) for each pixel, starting at t0 milliseconds. */
export function columns(
  p: Peaks,
  t0: number,
  msPerPx: number,
  width: number,
  out = new Float32Array(width * 2),
): Float32Array {
  const per = (msPerPx * p.rate) / 1000,
    k = Math.min(p.levels.length - 1, Math.max(0, Math.floor(Math.log2(Math.max(1, per))))),
    L = p.levels[k],
    n = L.length / 2,
    size = 2 ** k,
    s0 = (t0 * p.rate) / 1000 / size,
    d = per / size;
  for (let x = 0; x < width; x++) {
    let a = 0,
      b = 0;
    const i0 = Math.floor(s0 + x * d),
      i1 = Math.max(i0 + 1, Math.floor(s0 + (x + 1) * d));
    for (let i = Math.max(0, i0); i < i1 && i < n; i++) {
      if (L[i * 2] < a) a = L[i * 2];
      if (L[i * 2 + 1] > b) b = L[i * 2 + 1];
    }
    out[x * 2] = a / 127;
    out[x * 2 + 1] = b / 127;
  }
  return out;
}
