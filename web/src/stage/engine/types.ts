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

/** 演唱者。`part` 用於畫面顏色與網路訊息，同一首歌內不重複；`scorePart` 決定要唱哪些句子。 */
export type Singer = {
  part: Part;
  scorePart: Part;
  profile: Profile | null;
  /** 'local'：這台裝置的麥克風；'remote'：音高由網路送來；'none'：沒有麥克風。 */
  source: 'local' | 'remote' | 'none';
  /** source 為 local 時，對應第幾支本機麥克風。 */
  mic?: number;
  memberId?: string | null;
};
export type SongSource = { song: Song; chart: Chart | null; f0?: F0Track | null };
export type LoadOptions = {
  singers: Singer[];
  difficulty: Difficulty;
  startMs?: number;
  scoring?: boolean;
  /** 一支麥克風收到所有人的聲音，可能連同音樂與回音。 */ shared?: boolean;
};
/** 引擎需要跟隨的播放設定。位置另外用 seek 給。 */
export type Tune = {
  playing: boolean;
  rate: number;
  key: number;
  mix: Mix;
  loop: [number, number] | null;
  fillIn: boolean;
  /** 導唱只播這個人；見 `Transport.guide_voice` */ voice: GuideVoice | null;
};

export type EngineState = {
  status: 'empty' | 'loading' | 'ready' | 'failed';
  /** 已解碼比例 0–1。 */
  loaded: number;
  /** 播放中但資料還沒到。 */
  buffering: boolean;
  /** 瀏覽器要求先有操作才能出聲。 */
  locked: boolean;
  /** 評分模組是否可用。 */
  scoring: boolean;
  mics: MicState[];
};
export type MicState = {
  index: number;
  label: string;
  status: 'off' | 'starting' | 'on' | 'denied' | 'missing' | 'failed';
  /** 正在抑制嘯叫。 */ feedback?: boolean;
};

export type EngineEvents = {
  /** 歌曲時間（已扣延遲）。本機與遠端歌手都會送。 */
  pitch: { part: Part; frames: PitchFrame[]; local: boolean };
  live: { score: LiveScore; local: boolean };
  /** 麥克風音量，不論是否正在播放，約每秒 20 次。 */
  level: { mic: number; db: number; midi: number | null };
  /** 位置跳動：跳段、循環、暫停、繼續。 */
  jump: { from: number; to: number; reason: 'seek' | 'loop' | 'play' | 'pause' };
  ended: Record<string, never>;
  state: EngineState;
};

export interface StageEngine {
  readonly kind: 'browser' | 'native';
  /** 做得到的麥克風效果，介面依此隱藏其他項目。 */
  readonly fx: readonly FxFeature[];
  readonly state: EngineState;
  /** 喇叭此刻發出的歌曲位置（毫秒）。每個畫面呼叫。 */
  position(): number;
  readonly playing: boolean;
  /** 音訊引擎本身停了，重試前要換一個新的。 */
  readonly broken?: boolean;
  load(src: SongSource, opts: LoadOptions): Promise<void>;
  /** 更換演唱者或譜面但不重新載入聲音。`keep` 為真且譜面沒變時，留下來的人成績不中斷；否則評分重新開始。 */
  setSingers(
    singers: Singer[],
    chart: Chart | null,
    opts?: { keep?: boolean; scoring?: boolean; shared?: boolean },
  ): void;
  unload(): void;
  /** 淡出後停止，換歌或離開舞台前呼叫，聲音才不會突然切斷。下一次載入時恢復音量。 */
  hush?(ms: number): Promise<void>;
  setTune(t: Partial<Tune>): void;
  seek(ms: number): void;
  /** 演唱中微調歌詞與音符的時間；`ms` 是相對於載入時的差。評分不中斷。 */
  setOffset(ms: number): void;
  /** 讓瀏覽器允許出聲，必須在使用者操作中呼叫。 */
  unlock(): Promise<boolean>;
  /** 結束評分並取得成績，每位本機歌手一份。 */
  finish(): Promise<{ singer: Singer; score: ScoreResult }[]>;
  /** 要保留原聲的麥克風。`people` 以外的人先前的錄音立刻丟掉。原生引擎由主機錄音，沒有這兩項。 */
  setRecorded?(mics: Recorded[], people: string[]): void;
  /** 交出這首歌錄到的原聲。 */
  voices?(): Promise<Voiced[]>;
  /** 遠端歌手的音高與分數。 */
  pushPitch(part: Part, frames: PitchFrame[]): void;
  pushLive(score: LiveScore): void;
  /** Chain 模式：伴奏比房間時鐘晚多少毫秒。 */
  setPlaybackDelay(ms: number): void;
  /** 練習用：暫時改變原唱音量，null 為恢復 mix。 */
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
