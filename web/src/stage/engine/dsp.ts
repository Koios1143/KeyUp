import type { LiveScore } from '@/lib/api/types';
import { NsdfDetector, type Detector } from './detector';

/** crates/kara-wasm 產生的模組（`./wasm/kara.js`）。檔案不存在或載入失敗時退回 TypeScript 音高偵測。 */
export type WasmScorer = {
  push(t_ms: number, midi: number, confidence: number, rms_db: number): string | undefined;
  seek(ms: number): void;
  setKey(k: number): void;
  setRate(r: number): void;
  finish(): string;
  free(): void;
};
export type WasmBleed = {
  process(mic: Float32Array, l: Float32Array, r: Float32Array): void;
  latencyMs(): number;
  addGuide(d: Detector): void;
  filter(d: Detector): void;
  reset(): void;
  free(): void;
};
type Kara = {
  default(o: { module_or_path: string | URL }): Promise<unknown>;
  PitchDetector: { new (sr: number): Detector; listening(sr: number): Detector };
  Scorer: new (
    chart: string,
    part: string,
    key: number,
    difficulty: string,
    reference?: string,
  ) => WasmScorer;
  BleedCanceller: new (sr: number, maxDelayMs: number) => WasmBleed;
};
const js = import.meta.glob<Kara>('./wasm/kara.js'),
  bin = import.meta.glob<string>('./wasm/kara_bg.wasm', { query: '?url', import: 'default' });

export type Dsp = {
  wasm: boolean;
  detector(sr: number): Detector;
  /** 麥克風用：加上小模型，有伴奏漏音時也找得到歌聲 */ voice(sr: number): Detector;
  scorer: Kara['Scorer'] | null;
  bleed: Kara['BleedCanceller'] | null;
};
export async function loadDsp(): Promise<Dsp> {
  try {
    const load = js['./wasm/kara.js'],
      url = bin['./wasm/kara_bg.wasm'];
    if (!load || !url) throw new Error('not built');
    const m = await load();
    await m.default({ module_or_path: await url() });
    return {
      wasm: true,
      detector: (sr) => new m.PitchDetector(sr),
      voice: (sr) => m.PitchDetector.listening(sr),
      scorer: m.Scorer,
      bleed: m.BleedCanceller,
    };
  } catch (e) {
    console.warn('[stage] kara-wasm unavailable, scoring is off:', e);
    return {
      wasm: false,
      detector: (sr) => new NsdfDetector(sr),
      voice: (sr) => new NsdfDetector(sr),
      scorer: null,
      bleed: null,
    };
  }
}
export const parseLive = (s: string) => JSON.parse(s) as LiveScore;
