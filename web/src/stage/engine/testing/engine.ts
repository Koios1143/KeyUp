import type { Chart } from '@/lib/api/types';
import type { Recorded, Voiced } from '../take';
import type {
  EngineEvents,
  EngineState,
  LoadOptions,
  Singer,
  SongSource,
  StageEngine,
  Tune,
} from '../types';

/**
 * Stands in for the engine in `../browser`: produces no sound, records what the stage did to it,
 * and lets the test decide position and state.
 */
export class FakeEngine {
  static all: FakeEngine[] = [];
  static get last() {
    return FakeEngine.all.at(-1)!;
  }
  readonly kind = 'browser';
  readonly fx = [];
  broken = false;
  pos = 0;
  playing = false;
  disposed = false;
  micOptions: { mics: unknown[] } & Record<string, unknown> = { mics: [] };
  state: EngineState = {
    status: 'empty',
    loaded: 0,
    buffering: false,
    locked: false,
    scoring: true,
    mics: [],
  };
  seeks: number[] = [];
  loads: { src: SongSource; opts: LoadOptions }[] = [];
  cast: {
    singers: Singer[];
    chart: Chart | null;
    opts?: { keep?: boolean; scoring?: boolean; shared?: boolean };
  }[] = [];
  offsets: number[] = [];
  mics: Record<string, unknown>[] = [];
  private on_ = new Map<string, ((e: never) => void)[]>();
  constructor() {
    FakeEngine.all.push(this);
  }
  on<K extends keyof EngineEvents>(t: K, f: (e: EngineEvents[K]) => void) {
    this.on_.set(t, [...(this.on_.get(t) ?? []), f as never]);
    return () => {};
  }
  emit<K extends keyof EngineEvents>(t: K, e: EngineEvents[K]) {
    for (const f of this.on_.get(t) ?? []) f(e as never);
  }
  set(p: Partial<EngineState>) {
    this.state = { ...this.state, ...p };
    this.emit('state', this.state);
  }
  position() {
    return this.pos;
  }
  /**
   * Same as BrowserEngine: clear the previous song, including the recording settings, before
   * loading.
   */
  async load(src: SongSource, opts: LoadOptions) {
    this.unload();
    this.loads.push({ src, opts });
    this.pos = opts.startMs ?? 0;
    this.set({ status: 'ready', loaded: 1 });
  }
  unload() {
    this.setRecorded([], []);
    this.set({ status: 'empty' });
  }
  setSingers(singers: Singer[], chart: Chart | null, opts?: { keep?: boolean }) {
    this.cast.push({ singers, chart, opts });
  }
  setTune(t: Partial<Tune>) {
    this.playing = t.playing ?? this.playing;
  }
  setOffset(ms: number) {
    this.offsets.push(ms);
  }
  seek(ms: number) {
    this.seeks.push(ms);
    this.pos = ms;
  }
  async setMics(o: { mics: unknown[] }) {
    this.micOptions = o as never;
    this.mics.push(o as never);
  }
  setMaster() {}
  async setOutput() {}
  setGuard() {}
  setGuide() {}
  setMicFx() {}
  follow() {}
  pushPitch() {}
  pushLive() {}
  setPlaybackDelay() {}
  async unlock() {
    return true;
  }
  async finish(): Promise<unknown[]> {
    return this.scores;
  }
  scores: unknown[] = [];
  takes: Voiced[] = [];
  recorded: { mics: Recorded[]; people: string[] }[] = [];
  setRecorded(mics: Recorded[], people: string[]) {
    this.recorded.push({ mics, people });
  }
  async voices() {
    return this.takes;
  }
  dispose() {
    this.disposed = true;
  }
}
export const asEngine = (e: FakeEngine) => e as unknown as StageEngine;
/** Stands in for `@/lib/rtc`: no call and no phone microphone. */
export const fakeRtc = () => ({
  stageKind: () => 'stage',
  rtc: {
    phoneMics: [],
    hear() {},
    setShifts() {},
    onPitch: () => () => {},
    onLive: () => () => {},
    openStage: () => () => {},
    sendLive() {},
    sendPitch() {},
    resume: async () => {},
  },
});
