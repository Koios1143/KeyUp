/** 預覽的歌詞與旋律，和外觀設定的預覽是同一段自製短句。 */
import type { Chart, Line, Note } from '@/lib/api/types';
import { LINES, LOOP, voice } from '../settings/sample';

const ms = (s: number) => Math.round(s * 1000);
export const LOOP_MS = LOOP * 1000;
export function sampleChart(): Chart {
  const lines = LINES.map((l, i): Line => ({
    id: `l${i}`,
    start_ms: ms(l.tokens[0].start),
    end_ms: ms(l.tokens.at(-1)!.end),
    part: 'a',
    background: false,
    spoken: false,
    tokens: l.tokens.map((k) => ({
      text: k.text,
      start_ms: ms(k.start),
      end_ms: ms(k.end),
      ruby: k.ruby ?? null,
      roman: k.roman,
      confidence: 1,
    })),
    translations: { 'zh-Hant': l.translation },
    origin: 'user',
    confidence: 1,
  }));
  const notes = LINES.flatMap((l, i) =>
    l.tokens.map((k, j): Note => ({
      start_ms: ms(k.start),
      end_ms: ms(k.end) - 40,
      midi: k.midi,
      part: 'a',
      line: i,
      token: j,
      confidence: 1,
    })),
  );
  return {
    version: 1,
    song_id: 'sample',
    lines,
    notes,
    offset_ms: 0,
    beats_ms: [],
    downbeats_ms: [],
  };
}
export const sung = (t: number) => voice(t / 1000);
/** 什麼時候出現哪個判定。 */
export const MARKS = [
  { at: 2500, judge: 'good' },
  { at: 4900, judge: 'perfect' },
  { at: 7300, judge: 'great' },
  { at: 8850, judge: 'perfect' },
] as const;
