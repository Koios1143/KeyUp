/** Playback of other people's voices: alignment delay, volume, level meter. */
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
  /** Semitones to transpose */
  semis: number;
  fx: KaraVoice | null;
};
/** Delay added by transposing, the same as `REPLACE_LATENCY_MS` in kara-dsp. */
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
  /** Use the stage's AudioContext so voices go through the same output as the backing track. */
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
  /** The browser requires a user action before it can play sound. */
  get blocked() {
    return (this.nodes.size > 0 || !!this.own) && this.context.state === 'suspended';
  }
  resume() {
    return this.context.resume().catch(() => {});
  }

  add(id: string, stream: MediaStream) {
    this.remove(id);
    const ctx = this.context;
    // Chrome needs a media element to "consume" the remote track before WebAudio receives any
    // sound.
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
  /** `pad` in milliseconds, `volume` 0 to 1. Changes use a short ramp to avoid clicks. */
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
  /**
   * Shift this person's voice to the key of the backing track heard here. Played as is when the
   * browser does not support it.
   */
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
  /** How much later transposing makes this person's voice. */
  extraMs(id: string) {
    return this.nodes.get(id)?.fx ? SHIFT_MS : 0;
  }
  stream(id: string) {
    return this.nodes.get(id)?.stream ?? null;
  }
  /** Volume before muting, used to show who is talking. */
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
