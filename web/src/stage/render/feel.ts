import type { Note } from '@/lib/api/types';
import type { Hit } from '../chart/hits';

/** 歌聲分析比播放晚一點，唱完後等這麼久才判斷唱到多少。 */
const SETTLE = 70;
/** 放開一個音的動畫長度。 */
export const POP = 380;
/** 音高差多少以內算唱到；和上色的門檻相同。 */
const HIT = 0.35;

export type Feel = {
  /** 唱到的比例 0–1 */ share: number;
  /** 正在唱準：0–1 */ on: number;
  /** 連續撐住多久，1 為 1.2 秒以上 */ held: number;
  /** 放開動畫的進度 0–1；-1 為沒有 */ pop: number;
  /** 放開的力道 0–1 */ power: number;
  /** 沒唱到，變暗的程度 0–1 */ miss: number;
};
const clamp = (v: number) => Math.max(0, Math.min(1, v));

/** 一個音在歌曲時間 t 該有的反饋。只看時間與命中區段，所以暫停、倒轉與練習都會一致。 */
export function feel(
  n: Pick<Note, 'start_ms' | 'end_ms'>,
  hits: Hit[] | undefined,
  t: number,
): Feel {
  const f: Feel = { share: 0, on: 0, held: 0, pop: -1, power: 0, miss: 0 },
    len = Math.max(1, n.end_ms - n.start_ms);
  if (t < n.start_ms) return f;
  let sum = 0,
    from = 0,
    to = -Infinity,
    longest = 0;
  for (const h of hits ?? []) {
    if (h.c <= HIT) continue;
    sum += h.b - h.a;
    if (h.a - to > 60) from = h.a;
    to = h.b;
    longest = Math.max(longest, to - from);
  }
  f.share = clamp(sum / len);
  const age = t - n.end_ms - SETTLE;
  if (age < 0) {
    if (to > 0) {
      f.on = clamp(1 - (t - to - 90) / 110);
      f.held = clamp((to - from) / 1200);
    }
    return f;
  }
  if (f.share >= 0.5) {
    f.power = (0.45 + 0.55 * clamp((f.share - 0.5) / 0.35)) * (0.6 + 0.4 * clamp(longest / 700));
    f.held = clamp(longest / 1200);
    if (age < POP) f.pop = age / POP;
  } else f.miss = clamp(age / 200) * (1 - f.share);
  return f;
}
