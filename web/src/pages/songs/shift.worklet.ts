/**
 * Key change for previews: audio streams through in real time at unchanged speed. Uses the same
 * signalsmith-stretch as the stage.
 */
import { release, type AudioWorkletProcessorLike } from '@/stage/engine/capture.worklet';
import 'signalsmith-stretch';

export type ToShift = { t: 'key'; key: number } | { t: 'fresh' };
export type FromShift = { t: 'ready'; latency: number };
declare const sampleRate: number;
type Wasm = {
  HEAP8: Int8Array;
  exports?: { memory: WebAssembly.Memory };
  _setTransposeSemitones(s: number, limit: number): void;
  _setFormantSemitones(s: number, comp: boolean): void;
  _setFormantBase(f: number): void;
  _process(i: number, o: number): void;
  _reset(): void;
};
type StretchBase = AudioWorkletProcessorLike & {
  wasmModule: Wasm;
  wasmReady?: boolean;
  config: Record<string, unknown>;
  configure(): void;
  buffersIn: number[];
  buffersOut: number[];
  inputLatencySeconds: number;
  outputLatencySeconds: number;
};
const { base, register } = release();
const Base = base as unknown as new (o?: unknown) => StretchBase;

class Shift extends Base {
  /** The parent class takes over port; give it an empty one and keep the real one for ourselves. */
  // @ts-expect-error override as an accessor
  get port(): MessagePort {
    const s = this as unknown as { _p?: object };
    return (s._p ??= { postMessage() {}, onmessage: null }) as MessagePort;
  }
  private out: MessagePort;
  private key = 0;
  private set = false;
  constructor(o?: unknown) {
    super(o);
    this.out = super.port;
    this.out.onmessage = (e: MessageEvent<ToShift>) => {
      if (e.data.t === 'key') this.key = e.data.key;
      else if (this.set) this.wasmModule._reset();
    };
  }
  process(inputs: Float32Array[][], outputs: Float32Array[][]): boolean {
    const o = outputs[0],
      x = inputs[0];
    if (!this.wasmReady || !o?.length) return true;
    if (!this.set) {
      this.config = { blockMs: 120, intervalMs: 30, splitComputation: true };
      this.configure();
      this.set = true;
      this.out.postMessage({
        t: 'ready',
        latency: this.inputLatencySeconds + this.outputLatencySeconds,
      } satisfies FromShift);
    }
    if (!x?.length) return true; // No song connected: nothing to compute.
    const w = this.wasmModule,
      n = o[0].length,
      mem = () => (w.exports ? w.exports.memory.buffer : w.HEAP8.buffer) as ArrayBuffer;
    for (let c = 0; c < 2; c++) new Float32Array(mem(), this.buffersIn[c], n).set(x[c % x.length]);
    w._setTransposeSemitones(this.key, 8000 / sampleRate);
    w._setFormantSemitones(0, false);
    w._setFormantBase(0);
    w._process(n, n);
    for (let c = 0; c < o.length; c++) o[c].set(new Float32Array(mem(), this.buffersOut[c % 2], n));
    return true;
  }
}
register('kara-shift', Shift);
