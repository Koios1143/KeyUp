import type { LiveScore, Part, PitchFrame, Room, Transport } from '@/lib/api/types';
import { FX_FEATURES } from '@/lib/ui/voice-fx/fx';
import { wirePosition } from './clock';
import {
  Emitter,
  type EngineEvents,
  type EngineState,
  type LoadOptions,
  type SongSource,
  type StageEngine,
  type Tune,
} from './types';

type Link = {
  room(): Room | null;
  now(): number;
  on(type: 'pitch' | 'live', fn: (m: never) => void): () => void;
};
/**
 * Audio, microphones and scoring are all handled by the server's kara-audio. This only estimates
 * the position from the server clock and forwards events.
 * Commands are sent by the stage directly over WebSocket and the server applies them itself, so
 * setTune/seek need not send them again.
 */
export class NativeEngine implements StageEngine {
  readonly kind = 'native' as const;
  readonly fx = FX_FEATURES;
  state: EngineState = {
    status: 'empty',
    loaded: 0,
    buffering: false,
    locked: false,
    scoring: true,
    mics: [],
  };
  private events = new Emitter();
  private off: (() => void)[];
  private last = 0;
  private shown = NaN;
  private at = 0;
  private guideLevel: number | null = null;
  constructor(private link: Link) {
    this.off = [
      link.on('pitch', ((m: { part: Part; frames: PitchFrame[] }) => {
        this.events.emit('pitch', { part: m.part, frames: m.frames, local: false });
        const f = m.frames[m.frames.length - 1];
        if (f)
          this.events.emit('level', {
            mic: Math.max(0, 'abcdefgh'.indexOf(m.part)),
            db: f.rms_db,
            midi: f.midi ?? null,
          });
      }) as never),
      link.on('live', ((m: { score: LiveScore }) =>
        this.events.emit('live', { score: m.score, local: false })) as never),
    ];
  }
  private get transport(): Transport | null {
    return this.link.room()?.transport ?? null;
  }
  position() {
    const t = this.transport;
    if (!t) return 0;
    const p = wirePosition(t, this.link.now()),
      n = performance.now(),
      guess = this.shown + (n - this.at) * (t.playing ? t.rate : 0);
    // Move gradually toward each position correction from the server, to avoid jittering lyrics.
    this.shown =
      Number.isFinite(guess) && Math.abs(p - guess) < 120 ? guess + (p - guess) * 0.08 : p;
    this.at = n;
    if (Math.abs(p - this.last) > 1500 && this.last)
      this.events.emit('jump', { from: this.last, to: p, reason: 'seek' });
    this.last = p;
    return this.shown;
  }
  get playing() {
    return this.transport?.playing ?? false;
  }
  async load(_s: SongSource, _o: LoadOptions) {
    this.last = 0;
    this.shown = NaN;
    this.state = { ...this.state, status: 'ready', loaded: 1 };
    this.events.emit('state', this.state);
  }
  unload() {
    this.state = { ...this.state, status: 'empty', loaded: 0 };
    this.events.emit('state', this.state);
  }
  /** Assigned by the server per room. */
  setSingers() {}
  setOffset(_ms: number) {}
  setTune(_t: Partial<Tune>) {}
  seek(_ms: number) {}
  async unlock() {
    return true;
  }
  /** The server produces the score itself. */
  async finish() {
    return [];
  }
  pushPitch() {}
  pushLive() {}
  setPlaybackDelay(_ms: number) {}
  setGuide(level: number | null) {
    this.guideLevel = level;
  }
  /**
   * The native engine has no command for a temporary volume, so the stage sends set_mix instead.
   */
  get guide() {
    return this.guideLevel;
  }
  on<K extends keyof EngineEvents>(type: K, fn: (e: EngineEvents[K]) => void) {
    return this.events.on(type, fn);
  }
  dispose() {
    for (const f of this.off) f();
    this.events.clear();
  }
}
