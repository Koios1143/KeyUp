import type { ReverbKind, VoiceFx } from '@/lib/api/types';
import { FX_FEATURES, type FxFeature } from '@/lib/ui/voice-fx/fx';
import type { Mark } from './clock';
import type { FromFx, SongFx, ToFx } from './fx.worklet';
import fxUrl from './fx.worklet?worker&url';
import wasmUrl from './wasm/kara_bg.wasm?url';

/** 語音模組使用 WebAssembly SIMD；這個最小模組只用來確認瀏覽器支援。 */
const SIMD =
  typeof WebAssembly !== 'undefined' &&
  WebAssembly.validate(
    new Uint8Array([
      0, 97, 115, 109, 1, 0, 0, 0, 1, 5, 1, 96, 0, 1, 123, 3, 2, 1, 0, 10, 10, 1, 8, 0, 65, 0, 253,
      15, 253, 98, 11,
    ]),
  );
/** 退回 WebAudio 節點時做得到的效果。 */
export const BASIC_FX: readonly FxFeature[] = ['reverb', 'echo', 'eq', 'compressor'];
/** 這個瀏覽器做得到的效果。 */
export const WEB_FX: readonly FxFeature[] = SIMD ? FX_FEATURES : BASIC_FX;

/** 一支麥克風的效果。評分用的原聲不經過這裡。`output` 是立體聲。 */
export interface Voice {
  readonly input: AudioNode;
  readonly output: AudioNode;
  set(fx: VoiceFx): void;
  /** 只輸出回音、殘響與和聲：歌手直接從錄音介面聽到自己時使用。 */
  wetOnly(on: boolean): void;
  active(on: boolean): void;
  /** 防嘯叫：聲音從喇叭播出時使用。 */
  guard(on: boolean): void;
  song(s: VoiceSong): void;
  key(semitones: number, rate: number): void;
  marks(m: readonly Mark[], reset?: boolean): void;
  timing(rt: number, shift: number): void;
  dispose(): void;
}
export type VoiceSong = SongFx;

/** 載入語音模組；不支援或失敗時回傳 null，改用 WebAudio 節點。 */
export async function loadVoice(ctx: AudioContext): Promise<WebAssembly.Module | null> {
  if (!SIMD) return null;
  try {
    const [m] = await Promise.all([
      fetch(wasmUrl)
        .then((r) => {
          if (!r.ok) throw new Error(`${r.status}`);
          return r.arrayBuffer();
        })
        .then((b) => WebAssembly.compile(b)),
      ctx.audioWorklet.addModule(fxUrl),
    ]);
    return m;
  } catch (e) {
    console.warn('[stage] voice effects fall back to WebAudio', e);
    return null;
  }
}

export class KaraVoice implements Voice {
  readonly input: AudioWorkletNode;
  readonly output: AudioWorkletNode;
  private waiting: ((s: Extract<FromFx, { t: 'stats' }>) => void)[] = [];
  constructor(
    ctx: AudioContext,
    wasm: WebAssembly.Module,
    failed: () => void,
    howl: (active: boolean) => void = () => {},
  ) {
    const n =
      (this.input =
      this.output =
        new AudioWorkletNode(ctx, 'kara-fx', {
          numberOfInputs: 1,
          numberOfOutputs: 1,
          outputChannelCount: [2],
          channelCount: 1,
          channelCountMode: 'explicit',
          processorOptions: { wasm },
        }));
    n.port.onmessage = (e: MessageEvent<FromFx>) => {
      const m = e.data;
      if (m.t === 'stats') this.waiting.shift()?.(m);
      else if (m.t === 'feedback') howl(m.active);
      else {
        console.error('[stage] voice effects', m.message);
        if (m.t === 'failed') failed();
      }
    };
    n.onprocessorerror = () => {
      console.error('[stage] voice effects stopped');
      failed();
    };
  }
  private post(m: ToFx) {
    this.input.port.postMessage(m);
  }
  set(fx: VoiceFx) {
    this.post({ t: 'fx', fx: JSON.stringify(fx) });
  }
  wetOnly(on: boolean) {
    this.post({ t: 'wet', on });
  }
  active(on: boolean) {
    this.post({ t: 'active', on });
  }
  guard(on: boolean) {
    this.post({ t: 'guard', on });
  }
  song(song: VoiceSong) {
    this.post({ t: 'song', song });
  }
  key(key: number) {
    this.post({ t: 'key', key });
  }
  marks(marks: readonly Mark[], reset = false) {
    this.post({ t: 'marks', marks: [...marks], reset });
  }
  timing(rt: number, shift: number) {
    this.post({ t: 'timing', rt, shift });
  }
  /** 從上次呼叫到現在處理了幾個區塊、漏了幾次。供量測使用。 */
  stats() {
    return new Promise<{ blocks: number; gaps: number; silent: number }>((ok) => {
      this.waiting.push(ok);
      this.post({ t: 'stats' });
    });
  }
  dispose() {
    this.post({ t: 'stop' });
    this.input.disconnect();
  }
}

/** 跟著節拍的回音間隔：取拍長的整數倍或整數分之一，落在 200–420 ms。 */
export function beatEcho(beatMs: number): number {
  let t = beatMs;
  if (!(t > 0)) return 260;
  while (t > 420) t /= 2;
  while (t < 200) t *= 2;
  return t;
}
export const echoMs = (fx: VoiceFx, beatMs: number | null) =>
  Math.min(800, Math.max(40, fx.echo_sync && beatMs ? beatEcho(beatMs) : fx.echo_ms));

const ROOMS: Record<ReverbKind, { len: number; pre: number; damp: number; curve: number }> = {
  plate: { len: 1.5, pre: 0.008, damp: 0.6, curve: 3.4 },
  room: { len: 0.55, pre: 0.004, damp: 0.35, curve: 2.6 },
  hall: { len: 2.8, pre: 0.028, damp: 0.3, curve: 3 },
  spring: { len: 1.7, pre: 0.012, damp: 0.5, curve: 3.6 },
};
const made = new WeakMap<BaseAudioContext, Map<ReverbKind, AudioBuffer>>();
/** 用衰減雜訊產生的殘響，能量固定，換類型時音量一致。彈簧另外加上重複的反射。 */
export function impulse(ctx: BaseAudioContext, kind: ReverbKind): AudioBuffer {
  let all = made.get(ctx);
  if (!all) made.set(ctx, (all = new Map()));
  const old = all.get(kind);
  if (old) return old;
  const { len, pre, damp, curve } = ROOMS[kind],
    sr = ctx.sampleRate,
    n = Math.round(len * sr),
    from = Math.round(pre * sr),
    b = ctx.createBuffer(2, n, sr);
  for (let c = 0; c < 2; c++) {
    const d = b.getChannelData(c);
    let lp = 0,
      sum = 0;
    for (let i = from; i < n; i++) {
      const x = i / n;
      lp += (Math.random() * 2 - 1 - lp) * damp;
      let v = lp * (1 - x) ** curve;
      if (kind === 'spring') {
        const k = Math.round(0.038 * sr) + c * 97;
        if (i > from + k) v += 0.55 * d[i - k];
      }
      d[i] = v;
      sum += v * v;
    }
    const g = 1 / Math.sqrt(sum || 1);
    for (let i = 0; i < n; i++) d[i] *= g;
  }
  all.set(kind, b);
  return b;
}

/** 沒有語音模組時的替代：WebAudio 節點。沒有修音、和聲、變聲、消除齒音與防嘯叫。 */
export class BasicVoice implements Voice {
  readonly output: GainNode;
  private direct: GainNode;
  private bpm: number | null = null;
  private rate = 1;
  readonly input: GainNode;
  private dry: GainNode;
  private wet: GainNode;
  private low: BiquadFilterNode;
  private mid: BiquadFilterNode;
  private high: BiquadFilterNode;
  private comp: DynamicsCompressorNode;
  private echo: DelayNode;
  private again: GainNode;
  private echoOut: GainNode;
  private tone: BiquadFilterNode;
  private room: ConvolverNode;
  private roomIn: GainNode;
  private squeezed: boolean | null = null;
  private kind: ReverbKind | null = null;
  private fx: VoiceFx | null = null;
  private beat: number | null = null;
  constructor(private ctx: AudioContext) {
    const g = () => ctx.createGain(),
      f = (type: BiquadFilterType, hz: number) => {
        const x = ctx.createBiquadFilter();
        x.type = type;
        x.frequency.value = hz;
        return x;
      };
    this.input = g();
    this.dry = g();
    this.wet = g();
    this.output = g();
    this.direct = g();
    this.dry.connect(this.direct).connect(this.output);
    this.wet.connect(this.output);
    this.low = f('lowshelf', 180);
    this.mid = f('peaking', 1400);
    this.mid.Q.value = 0.7;
    this.high = f('highshelf', 5200);
    this.comp = ctx.createDynamicsCompressor();
    this.comp.attack.value = 0.004;
    this.comp.release.value = 0.16;
    this.comp.knee.value = 18;
    this.input.connect(this.low).connect(this.mid).connect(this.high);
    this.echo = ctx.createDelay(1);
    this.again = g();
    this.echoOut = g();
    this.tone = f('lowpass', 4600);
    this.room = ctx.createConvolver();
    this.room.normalize = false;
    this.roomIn = g();
    this.dry.connect(this.echo);
    this.echo.connect(this.tone).connect(this.again).connect(this.echo);
    this.tone.connect(this.echoOut).connect(this.wet);
    this.dry.connect(this.roomIn);
    this.room.connect(this.wet);
  }
  set(fx: VoiceFx) {
    this.fx = fx;
    this.apply();
  }
  wetOnly(on: boolean) {
    this.direct.gain.setTargetAtTime(on ? 0 : 1, this.ctx.currentTime, 0.02);
  }
  active() {}
  guard() {}
  marks() {}
  timing() {}
  song(s: VoiceSong) {
    this.bpm = s.bpm;
    this.tempo();
  }
  key(_: number, rate: number) {
    this.rate = rate;
    this.tempo();
  }
  private tempo() {
    const ms = this.bpm ? 60000 / this.bpm / this.rate : null;
    if (ms !== this.beat) {
      this.beat = ms;
      if (this.fx?.echo_sync) this.apply();
    }
  }
  private apply() {
    const fx = this.fx;
    if (!fx) return;
    const t = this.ctx.currentTime,
      to = (p: AudioParam, v: number, s = 0.025) => p.setTargetAtTime(v, t, s);
    to(this.low.gain, fx.bass_db);
    to(this.mid.gain, fx.mid_db);
    to(this.high.gain, fx.treble_db);
    const c = fx.compressor;
    to(this.comp.threshold, -14 - 22 * c);
    to(this.comp.ratio, 1 + 5 * c);
    if (c > 0 !== this.squeezed) {
      this.squeezed = c > 0;
      this.high.disconnect();
      this.comp.disconnect();
      if (c > 0) this.high.connect(this.comp).connect(this.dry);
      else this.high.connect(this.dry);
    } // 壓縮器有約 6 ms 延遲，不用時不經過
    to(this.echo.delayTime, echoMs(fx, this.beat) / 1000, 0.08);
    to(this.again.gain, fx.echo_feedback);
    to(this.echoOut.gain, fx.echo);
    if (fx.reverb > 0 && this.kind !== fx.reverb_kind) {
      if (this.kind === null) this.roomIn.connect(this.room);
      this.kind = fx.reverb_kind;
      this.room.buffer = impulse(this.ctx, fx.reverb_kind);
    } else if (fx.reverb <= 0 && this.kind !== null) {
      this.roomIn.disconnect();
      this.kind = null;
    }
    to(this.roomIn.gain, fx.reverb * 1.1);
  }
  dispose() {
    for (const n of [
      this.output,
      this.direct,
      this.input,
      this.low,
      this.mid,
      this.high,
      this.comp,
      this.dry,
      this.wet,
      this.echo,
      this.tone,
      this.again,
      this.echoOut,
      this.roomIn,
      this.room,
    ])
      n.disconnect();
  }
}
