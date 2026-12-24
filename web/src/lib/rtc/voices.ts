/** 播放其他人的聲音：對齊用的等待時間、音量、音量表。 */
type Node = { el: HTMLAudioElement; src: MediaStreamAudioSourceNode; delay: DelayNode; gain: GainNode; meter: AnalyserNode; stream: MediaStream; pad: number; vol: number };
const buf = new Float32Array(512);
export function meterLevel(a: AnalyserNode): number { a.getFloatTimeDomainData(buf); let s = 0; for (const x of buf) s += x * x; const db = 10 * Math.log10(s / buf.length + 1e-9); return Math.min(1, Math.max(0, (db + 60) / 50)); }

export class Voices {
  private nodes = new Map<string, Node>(); private own: AudioContext | null = null; private out: { ctx: AudioContext; dest: AudioNode } | null = null;
  /** 使用舞台的 AudioContext，歌聲就會與伴奏走同一條輸出。 */
  use(ctx: AudioContext, dest: AudioNode) { const list = [...this.nodes].map(([id, n]) => [id, n.stream] as const); for (const [id] of list) this.remove(id); this.out = { ctx, dest }; for (const [id, s] of list) this.add(id, s); return () => { if (this.out?.ctx === ctx) { const again = [...this.nodes].map(([id, n]) => [id, n.stream] as const); for (const [id] of again) this.remove(id); this.out = null; for (const [id, s] of again) this.add(id, s); } }; }
  get context(): AudioContext { return this.out?.ctx ?? (this.own ??= new AudioContext({ latencyHint: 'interactive', sampleRate: 48000 })); }
  private get dest(): AudioNode { return this.out?.dest ?? this.context.destination; }
  get outputMs() { const c = this.context; return ((c.outputLatency || 0) + (c.baseLatency || 0)) * 1000; }
  /** 瀏覽器要求使用者操作後才能出聲。 */
  get blocked() { return (this.nodes.size > 0 || !!this.own) && this.context.state === 'suspended'; }
  resume() { return this.context.resume().catch(() => {}); }

  add(id: string, stream: MediaStream) {
    this.remove(id); const ctx = this.context;
    // Chrome 需要有媒體元素「使用」遠端音軌，WebAudio 才收得到聲音。
    const el = new Audio(); el.muted = true; el.srcObject = stream; void el.play().catch(() => {});
    const src = ctx.createMediaStreamSource(stream), delay = ctx.createDelay(2), gain = ctx.createGain(), meter = ctx.createAnalyser();
    meter.fftSize = 512; gain.gain.value = 0; src.connect(meter); src.connect(delay).connect(gain).connect(this.dest);
    this.nodes.set(id, { el, src, delay, gain, meter, stream, pad: -1, vol: -1 });
  }
  remove(id: string) { const n = this.nodes.get(id); if (!n) return; n.src.disconnect(); n.delay.disconnect(); n.gain.disconnect(); n.el.srcObject = null; this.nodes.delete(id); }
  /** `pad` 毫秒、`volume` 0–1。變化用短斜坡，避免爆音。 */
  set(id: string, pad: number, volume: number) {
    const n = this.nodes.get(id); if (!n) return; const t = n.gain.context.currentTime, p = Math.min(1.9, Math.max(0, pad / 1000));
    if (Math.abs(p - n.pad) > 0.002) { if (n.pad < 0) n.delay.delayTime.value = p; else n.delay.delayTime.setTargetAtTime(p, t, 0.15); n.pad = p; }
    if (volume !== n.vol) { n.gain.gain.setTargetAtTime(volume, t, 0.03); n.vol = volume; }
  }
  stream(id: string) { return this.nodes.get(id)?.stream ?? null; }
  /** 靜音前的音量，用來顯示誰在說話。 */
  level(id: string) { const n = this.nodes.get(id); return n && n.src.context.state === 'running' ? meterLevel(n.meter) : 0; }
  close() { for (const id of [...this.nodes.keys()]) this.remove(id); void this.own?.close().catch(() => {}); this.own = null; }
}
