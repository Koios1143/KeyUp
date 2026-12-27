/**
 * Measure the round-trip latency of "playback → speaker → microphone → received" in the browser.
 */
export function chirp(sr: number, ms = 60) {
  const n = Math.round((sr * ms) / 1000),
    out = new Float32Array(n),
    f0 = 900,
    f1 = 6500;
  let ph = 0;
  for (let i = 0; i < n; i++) {
    ph += (2 * Math.PI * (f0 + ((f1 - f0) * i) / n)) / sr;
    out[i] = Math.sin(ph) * (0.5 - 0.5 * Math.cos((2 * Math.PI * i) / (n - 1)));
  }
  return out;
}
/**
 * Find the delay of each test tone by normalized cross-correlation and take the median. `starts`
 * are the sample positions in the recording that correspond to the playback times.
 */
export function findDelay(
  ref: Float32Array,
  rec: Float32Array,
  starts: number[],
  sr: number,
  maxMs = 500,
) {
  let e = 0;
  for (const x of ref) e += x * x;
  const hits: { ms: number; r: number }[] = [],
    span = Math.round((sr * maxMs) / 1000),
    n = ref.length;
  for (const s of starts) {
    let power = 0,
      best = 0,
      at = 0;
    for (let i = 0; i < n; i++) power += (rec[s + i] ?? 0) ** 2;
    for (let lag = 0; lag < span; lag++) {
      const o = s + lag;
      let c = 0;
      for (let i = 0; i < n; i += 2) c += ref[i] * (rec[o + i] ?? 0);
      const r = (2 * Math.abs(c)) / Math.sqrt(e * power + 1e-9);
      if (r > best && power > 1e-7) {
        best = r;
        at = lag;
      }
      power += (rec[o + n] ?? 0) ** 2 - (rec[o] ?? 0) ** 2;
      if (power < 0) power = 0;
    }
    hits.push({ ms: (at / sr) * 1000, r: Math.min(1, best) });
  }
  const mid = (a: number[]) => [...a].sort((x, y) => x - y)[a.length >> 1] ?? 0,
    ms = mid(hits.map((h) => h.ms));
  const agree = hits.filter((h) => Math.abs(h.ms - ms) < 3).length / (hits.length || 1);
  return {
    round_trip_ms: ms,
    confidence: agree < 0.6 ? agree * 0.5 : agree * Math.min(1, mid(hits.map((h) => h.r)) / 0.4),
  };
}

const TAP = `registerProcessor('tap',class extends AudioWorkletProcessor{process(i){const c=i[0][0];if(c)this.port.postMessage({f:currentFrame,d:c.slice()});return true}})`;
export async function measure(input?: string, output?: string, signal?: AbortSignal) {
  const stream = await navigator.mediaDevices.getUserMedia({
    audio: {
      deviceId: input ? { exact: input } : undefined,
      echoCancellation: false,
      noiseSuppression: false,
      autoGainControl: false,
    },
  });
  const ctx = new AudioContext({ latencyHint: 'interactive' });
  try {
    if (output && 'setSinkId' in ctx)
      await (ctx as AudioContext & { setSinkId(id: string): Promise<void> })
        .setSinkId(output)
        .catch(() => {});
    await ctx.resume();
    const url = URL.createObjectURL(new Blob([TAP], { type: 'text/javascript' }));
    await ctx.audioWorklet.addModule(url);
    URL.revokeObjectURL(url);
    const sr = ctx.sampleRate,
      ref = chirp(sr),
      buf = ctx.createBuffer(1, ref.length, sr);
    buf.copyToChannel(ref, 0);
    const tap = new AudioWorkletNode(ctx, 'tap', { numberOfOutputs: 0 }),
      rec = new Float32Array(sr * 6);
    let base = -1;
    tap.port.onmessage = (e: MessageEvent<{ f: number; d: Float32Array }>) => {
      if (base < 0) base = e.data.f;
      const at = e.data.f - base;
      if (at + e.data.d.length <= rec.length) rec.set(e.data.d, at);
    };
    ctx.createMediaStreamSource(stream).connect(tap);
    const t0 = ctx.currentTime + 0.6,
      times = [0, 1, 2, 3, 4].map((i) => t0 + i * 0.7);
    for (const at of times) {
      const s = ctx.createBufferSource();
      s.buffer = buf;
      s.connect(ctx.destination);
      s.start(at);
    }
    await new Promise<void>((ok, no) => {
      const id = setTimeout(ok, 4400);
      signal?.addEventListener('abort', () => {
        clearTimeout(id);
        no(new DOMException('', 'AbortError'));
      });
    });
    if (base < 0) return { round_trip_ms: 0, confidence: 0 };
    return findDelay(
      ref,
      rec,
      times.map((x) => Math.round(x * sr) - base),
      sr,
    );
  } finally {
    stream.getTracks().forEach((x) => x.stop());
    await ctx.close();
  }
}
