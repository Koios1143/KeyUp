/**
 * Microphone effects: the VoiceChain from kara-dsp. It only processes the audio that is heard; the
 * raw voice used for scoring takes a separate path (kara-mic).
 * The playback position is converted from the Mark forwarded by the main thread, so pitch
 * correction, harmony and tempo echo line up with the song.
 */
import { initSync, VoiceChain } from './wasm/kara.js';
import { Timeline, type Mark } from './clock';

export type SongFx = { chart: string | null; key: string | null; bpm: number | null };
export type ToFx =
  | { t: 'fx'; fx: string }
  | { t: 'song'; song: SongFx }
  | { t: 'key'; key: number }
  | { t: 'marks'; marks: Mark[]; reset: boolean }
  | { t: 'timing'; rt: number; shift: number }
  | { t: 'guard'; on: boolean }
  | { t: 'wet'; on: boolean }
  | { t: 'active'; on: boolean }
  | { t: 'stop' }
  | { t: 'stats' };
export type FromFx =
  | { t: 'feedback'; active: boolean; hz: number }
  | { t: 'failed' | 'rejected'; message: string }
  | { t: 'stats'; blocks: number; gaps: number; silent: number };

declare const currentFrame: number;
declare const sampleRate: number;
declare const AudioWorkletProcessor: new () => { readonly port: MessagePort };
declare function registerProcessor(name: string, ctor: unknown): void;

class Fx extends AudioWorkletProcessor {
  private chain: VoiceChain | null = null;
  private time = new Timeline(4);
  private rt = 0.05;
  private shift = 0;
  private told = '';
  private on = true;
  private alive = true;
  private howl = false;
  private zero = new Float32Array(128);
  private side = new Float32Array(128);
  private stats = { blocks: 0, gaps: 0, silent: 0 };
  private last = -1;
  constructor({ processorOptions: { wasm } }: { processorOptions: { wasm: WebAssembly.Module } }) {
    super();
    try {
      initSync({ module: wasm });
      this.chain = new VoiceChain(sampleRate);
    } catch (e) {
      this.fail(e);
    }
    this.port.onmessage = (e: MessageEvent<ToFx>) => {
      try {
        this.handle(e.data);
      } catch (err) {
        this.port.postMessage({ t: 'rejected', message: String(err) } satisfies FromFx);
      }
    }; // An invalid setting is just skipped, keeping the current effects.
  }
  private fail(e: unknown) {
    this.chain = null;
    this.port.postMessage({ t: 'failed', message: String(e) } satisfies FromFx);
  }
  private handle(m: ToFx) {
    const c = this.chain;
    switch (m.t) {
      case 'fx':
        c?.setFx(m.fx);
        break;
      case 'song':
        c?.setSong(m.song.chart, m.song.key, m.song.bpm);
        this.told = '';
        break;
      case 'key':
        c?.setKey(m.key);
        break;
      case 'marks':
        if (m.reset) this.time.clear();
        for (const x of m.marks) this.time.push(x);
        this.told = '';
        break;
      case 'timing':
        this.rt = m.rt;
        this.shift = m.shift;
        this.told = '';
        break;
      case 'guard':
        c?.setFeedbackGuard(m.on);
        this.heard();
        break;
      case 'wet':
        c?.setWetOnly(m.on);
        break;
      case 'active':
        this.on = m.on;
        if (!m.on) this.heard(false);
        break;
      case 'stop':
        this.alive = false;
        this.chain = null;
        c?.free();
        break;
      case 'stats':
        this.port.postMessage({ t: 'stats', ...this.stats } satisfies FromFx);
        this.stats = { blocks: 0, gaps: 0, silent: 0 };
        this.last = -1;
        break;
    }
  }
  /** Notify once when howling starts or ends. */
  private heard(active = this.chain?.feedbackActive ?? false) {
    if (active === this.howl) return;
    this.howl = active;
    this.port.postMessage({
      t: 'feedback',
      active,
      hz: this.chain?.feedbackHz ?? 0,
    } satisfies FromFx);
  }
  process(inputs: Float32Array[][], outputs: Float32Array[][]): boolean {
    const c = this.chain,
      x = inputs[0]?.[0],
      l = outputs[0]?.[0];
    if (!c || !l) return this.alive;
    const r = outputs[0][1] ?? this.side;
    const s = this.stats;
    s.blocks++;
    if (this.last >= 0 && currentFrame !== this.last + 128) s.gaps++;
    this.last = currentFrame;
    if (!x) s.silent++;
    if (!this.on) return true;
    // The position the singer heard when producing this sample is the one played one round-trip
    // latency earlier; after that VoiceChain advances on its own, and only needs telling again when
    // the section changes.
    const at = currentFrame / sampleRate - this.rt,
      m = this.time.mark(at),
      rate = this.time.rate(at),
      told = m ? `${m.at}:${m.pos}:${rate}` : 'none';
    if (told !== this.told) {
      this.told = told;
      c.setPosition(m && rate > 0 ? this.time.position(at) - this.shift : NaN, rate || 1);
    }
    c.process(x ?? this.zero, l, r);
    this.heard();
    return true;
  }
}
registerProcessor('kara-fx', Fx);
