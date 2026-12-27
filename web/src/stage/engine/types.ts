import type {
  Chart,
  Difficulty,
  F0Track,
  GuideVoice,
  LiveScore,
  Mix,
  Part,
  PitchFrame,
  Profile,
  ScoreResult,
  Song,
} from '@/lib/api/types';
import type { FxFeature } from '@/lib/ui/voice-fx/fx';
import type { Recorded, Voiced } from './take';

/**
 * A singer. `part` is used for screen color and network messages and is unique within a song;
 * `scorePart` decides which lines are sung.
 */
export type Singer = {
  part: Part;
  scorePart: Part;
  profile: Profile | null;
  /**
   * 'local': this device's microphone; 'remote': pitch arrives over the network; 'none': no
   * microphone.
   */
  source: 'local' | 'remote' | 'none';
  /** When source is local, which local microphone it is. */
  mic?: number;
  memberId?: string | null;
};
export type SongSource = { song: Song; chart: Chart | null; f0?: F0Track | null };
export type LoadOptions = {
  singers: Singer[];
  difficulty: Difficulty;
  startMs?: number;
  scoring?: boolean;
  /** One microphone picks up everyone's voice, possibly along with the music and echo. */
  shared?: boolean;
};
/** Playback settings the engine must follow. The position is given separately with seek. */
export type Tune = {
  playing: boolean;
  rate: number;
  key: number;
  mix: Mix;
  loop: [number, number] | null;
  fillIn: boolean;
  /** The guide vocals play only this person; see `Transport.guide_voice` */
  voice: GuideVoice | null;
};

export type EngineState = {
  status: 'empty' | 'loading' | 'ready' | 'failed';
  /** Fraction decoded, 0 to 1. */
  loaded: number;
  /** Playing, but the data has not arrived yet. */
  buffering: boolean;
  /** The browser requires a user action before it can produce sound. */
  locked: boolean;
  /** Whether the scoring module is available. */
  scoring: boolean;
  mics: MicState[];
};
export type MicState = {
  index: number;
  label: string;
  status: 'off' | 'starting' | 'on' | 'denied' | 'missing' | 'failed';
  /** Howling is being suppressed. */
  feedback?: boolean;
};

export type EngineEvents = {
  /** Song time (latency already subtracted). Sent for both local and remote singers. */
  pitch: { part: Part; frames: PitchFrame[]; local: boolean };
  live: { score: LiveScore; local: boolean };
  /** Microphone level, whether or not anything is playing, about 20 times per second. */
  level: { mic: number; db: number; midi: number | null };
  /** Position jumps: section jump, loop, pause, resume. */
  jump: { from: number; to: number; reason: 'seek' | 'loop' | 'play' | 'pause' };
  ended: Record<string, never>;
  state: EngineState;
};

export interface StageEngine {
  readonly kind: 'browser' | 'native';
  /** The microphone effects that are possible; the UI hides the others based on this. */
  readonly fx: readonly FxFeature[];
  readonly state: EngineState;
  /** The song position (milliseconds) the speakers are emitting right now. Called every frame. */
  position(): number;
  readonly playing: boolean;
  /** The audio engine itself has stopped and must be replaced before retrying. */
  readonly broken?: boolean;
  load(src: SongSource, opts: LoadOptions): Promise<void>;
  /**
   * Change the singers or chart without reloading audio. With `keep` true and an unchanged chart,
   * those who stay keep their score uninterrupted; otherwise scoring restarts.
   */
  setSingers(
    singers: Singer[],
    chart: Chart | null,
    opts?: { keep?: boolean; scoring?: boolean; shared?: boolean },
  ): void;
  unload(): void;
  /**
   * Fade out and then stop. Called before changing songs or leaving the stage, so the sound is not
   * cut off abruptly. The volume is restored on the next load.
   */
  hush?(ms: number): Promise<void>;
  setTune(t: Partial<Tune>): void;
  seek(ms: number): void;
  /**
   * Nudge the timing of lyrics and notes while singing; `ms` is the difference from the value at
   * load time. Scoring is not interrupted.
   */
  setOffset(ms: number): void;
  /** Get the browser to allow sound; must be called from within a user action. */
  unlock(): Promise<boolean>;
  /** End scoring and get the results, one per local singer. */
  finish(): Promise<{ singer: Singer; score: ScoreResult }[]>;
  /**
   * Microphones whose raw voice is to be kept. Earlier recordings of anyone not in `people` are
   * discarded immediately. With the native engine the host records, so it has neither of these two.
   */
  setRecorded?(mics: Recorded[], people: string[]): void;
  /** Hand over the raw voice recorded for this song. */
  voices?(): Promise<Voiced[]>;
  /** Pitch and score of remote singers. */
  pushPitch(part: Part, frames: PitchFrame[]): void;
  pushLive(score: LiveScore): void;
  /** Chain mode: how many milliseconds the backing track lags the room clock. */
  setPlaybackDelay(ms: number): void;
  /** For practice: change the original vocal volume temporarily; null restores the mix. */
  setGuide(level: number | null): void;
  on<K extends keyof EngineEvents>(type: K, fn: (e: EngineEvents[K]) => void): () => void;
  dispose(): void;
}

export class Emitter {
  private map = new Map<string, Set<(e: never) => void>>();
  on<K extends keyof EngineEvents>(type: K, fn: (e: EngineEvents[K]) => void) {
    let s = this.map.get(type);
    if (!s) this.map.set(type, (s = new Set()));
    s.add(fn as never);
    return () => {
      s.delete(fn as never);
    };
  }
  emit<K extends keyof EngineEvents>(type: K, e: EngineEvents[K]) {
    for (const f of this.map.get(type) ?? []) (f as (e: EngineEvents[K]) => void)(e);
  }
  clear() {
    this.map.clear();
  }
}
