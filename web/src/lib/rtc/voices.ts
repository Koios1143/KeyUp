/** 播放其他人的聲音：對齊用的等待時間、音量、音量表。 */
import { KaraVoice, loadVoice } from '@/stage/engine/voice';
import { presetFx } from '@/lib/ui/voice-fx/fx';

type Node = {
  el: HTMLAudioElement;
  src: MediaStreamAudioSourceNode;
  delay: DelayNode;
  gain: GainNode;
  meter: AnalyserNode;
  stream: MediaStream;
  pad: number;
  vol: number;
  /** 移調幾個半音 */ semis: number;
  fx: KaraVoice | null;
};
/** 移調要等的時間，和 kara-dsp 的 `REPLACE_LATENCY_MS` 相同。 */
export const SHIFT_MS = 20;
const buf = new Float32Array(512);
export function meterLevel(a: AnalyserNode): number {
  a.getFloatTimeDomainData(buf);
  let s = 0;
  for (const x of buf) s += x * x;
  const db = 10 * Math.log10(s / buf.length + 1e-9);
  return Math.min(1, Math.max(0, (db + 60) / 50));
}

export class Voices {
  private nodes = new Map<string, Node>();
  private own: AudioContext | null = null;
  private out: { ctx: AudioContext; dest: AudioNode } | null = null;
  /** 使用舞台的 AudioContext，歌聲就會與伴奏走同一條輸出。 */
  use(ctx: AudioContext, dest: AudioNode) {
    const list = [...this.nodes].map(([id, n]) => [id, n.stream] as const);
    for (const [id] of list) this.remove(id);
    this.out = { ctx, dest };
    for (const [id, s] of list) this.add(id, s);
    return () => {
      if (this.out?.ctx === ctx) {
        const again = [...this.nodes].map(([id, n]) => [id, n.stream] as const);
        for (const [id] of again) this.remove(id);
        this.out = null;
        for (const [id, s] of again) this.add(id, s);
      }
    };
  }
  get context(): AudioContext {
    return (
      this.out?.ctx ??
      (this.own ??= new AudioContext({ latencyHint: 'interactive', sampleRate: 48000 }))
    );
  }
  private get dest(): AudioNode {
    return this.out?.dest ?? this.context.destination;
  }
  get outputMs() {
    const c = this.context;
    return ((c.outputLatency || 0) + (c.baseLatency || 0)) * 1000;
  }
  /** 瀏覽器要求使用者操作後才能出聲。 */
  get blocked() {
    return (this.nodes.size > 0 || !!this.own) && this.context.state === 'suspended';
  }
  resume() {
    return this.context.resume().catch(() => {});
  }

  add(id: string, stream: MediaStream) {
    this.remove(id);
    const ctx = this.context;
    // Chrome 需要有媒體元素「使用」遠端音軌，WebAudio 才收得到聲音。
    const el = new Audio();
    el.muted = true;
    el.srcObject = stream;
    void el.play().catch(() => {});
    const src = ctx.createMediaStreamSource(stream),
      delay = ctx.createDelay(2),
      gain = ctx.createGain(),
      meter = ctx.createAnalyser();
    meter.fftSize = 512;
    gain.gain.value = 0;
    src.connect(meter);
    src.connect(delay).connect(gain).connect(this.dest);
    this.nodes.set(id, {
      el,
      src,
      delay,
      gain,
      meter,
      stream,
      pad: -1,
      vol: -1,
      semis: 0,
      fx: null,
    });
  }
  remove(id: string) {
    const n = this.nodes.get(id);
    if (!n) return;
    n.fx?.dispose();
    n.src.disconnect();
    n.delay.disconnect();
    n.gain.disconnect();
    n.el.srcObject = null;
    this.nodes.delete(id);
  }
  /** `pad` 毫秒、`volume` 0–1。變化用短斜坡，避免爆音。 */
  set(id: string, pad: number, volume: number) {
    const n = this.nodes.get(id);
    if (!n) return;
    const t = n.gain.context.currentTime,
      p = Math.min(1.9, Math.max(0, pad / 1000));
    if (Math.abs(p - n.pad) > 0.002) {
      if (n.pad < 0) n.delay.delayTime.value = p;
      else n.delay.delayTime.setTargetAtTime(p, t, 0.15);
      n.pad = p;
    }
    if (volume !== n.vol) {
      n.gain.gain.setTargetAtTime(volume, t, 0.03);
      n.vol = volume;
    }
  }
  private modules = new WeakMap<AudioContext, Promise<WebAssembly.Module | null>>();
  private module(ctx: AudioContext) {
    let m = this.modules.get(ctx);
    if (!m) this.modules.set(ctx, (m = loadVoice(ctx)));
    return m;
  }
  /** 把這個人的歌聲移到我聽到的伴奏的 Key。瀏覽器不支援時照原樣播放。 */
  shift(id: string, semis: number) {
    const n = this.nodes.get(id);
    if (!n || n.semis === semis) return;
    n.semis = semis;
    const set = () => n.fx?.set({ ...presetFx('off'), voice_shift: semis });
    if (!semis) {
      const fx = n.fx;
      if (fx) {
        n.fx = null;
        n.src.disconnect(fx.input);
        fx.dispose();
        n.src.connect(n.delay);
      }
      return;
    }
    if (n.fx) {
      set();
      return;
    }
    const ctx = this.context;
    void this.module(ctx).then((wasm) => {
      if (!wasm || n.fx || !n.semis || this.nodes.get(id) !== n) return;
      const fx = new KaraVoice(ctx, wasm, () => this.shift(id, 0));
      n.fx = fx;
      fx.set({ ...presetFx('off'), voice_shift: n.semis });
      n.src.disconnect(n.delay);
      n.src.connect(fx.input);
      fx.output.connect(n.delay);
    });
  }
  /** 移調讓這個人的聲音再晚多少。 */
  extraMs(id: string) {
    return this.nodes.get(id)?.fx ? SHIFT_MS : 0;
  }
  stream(id: string) {
    return this.nodes.get(id)?.stream ?? null;
  }
  /** 靜音前的音量，用來顯示誰在說話。 */
  level(id: string) {
    const n = this.nodes.get(id);
    return n && n.src.context.state === 'running' ? meterLevel(n.meter) : 0;
  }
  close() {
    for (const id of [...this.nodes.keys()]) this.remove(id);
    void this.own?.close().catch(() => {});
    this.own = null;
  }
}
