/** 影片裡什麼時候出現誰的名片、歌名與結尾。全部只由歌曲時間決定，預覽和匯出一定相同。時間都是歌曲毫秒；`rate` 是演唱的速度，動畫的長度要乘上它，看起來才一樣快。 */
import type { Judge, Part, ScoreResult } from '@/lib/api/types';
import { LEAD_MS } from '@/stage/chart/lyrics';
import { GAP_MS, type Prepared } from '@/stage/chart/prepare';

export type Mode =
  /** 一個人 */ 'solo' | /** 輪流，一次一張名片 */ 'relay' | /** 一起唱，排成一列 */ 'group';
/** `who` 是歌手的順序編號。 */
export type Shown = { who: number[]; from: number; to: number };
export type Cards = { mode: Mode; cards: Shown[]; next: Shown[] };
export type Intro = {
  from: number;
  to: number;
  /** 前奏夠長，歌名放在歌詞的位置；否則只在角落顯示小字 */ big: boolean;
};

export const IN_MS = 460,
  OUT_MS = 300;
/** 換人最多提早這麼久，讓下一位先被看到。 */
const EARLY = 1500;
/** 「下一位」提早多久出現，與至少要停留多久。 */
const NEXT = 4000,
  NEXT_MIN = 1200;
const clamp = (v: number, a = 0, z = 1) => Math.max(a, Math.min(z, v));
/** 開頭與結尾都放慢。 */
export const ease = (x: number) => {
  const k = clamp(x);
  return k * k * (3 - 2 * k);
};
/** 很快到位，慢慢停下。 */
export const settle = (x: number) => 1 - (1 - clamp(x)) ** 4;

/** `start` 是影片從歌曲的哪裡開始；從中間開始時，歌名與名片在那裡進場。 */
export function introOf(p: Prepared, end: number, rate = 1, start = 0): Intro {
  const from = start + 300 * rate,
    q = p.paragraphs.find((x) => x.end > start),
    first = q ? q.start - LEAD_MS - 200 : end - 6000 * rate,
    to = Math.min(first, start + 7000 * rate);
  return to - from >= 3500 * rate
    ? { from, to, big: true }
    : { from, to: Math.min(start + 5000 * rate, end), big: false };
}
type Turn = { part: Part; start: number; end: number };
/** 同一個人連續的句子算一輪；中間隔著間奏時分開。 */
export function turns(p: Prepared): Turn[] {
  const out: Turn[] = [];
  for (const l of p.lines) {
    if (l.background) continue;
    const q = out[out.length - 1];
    if (q && q.part === l.part && l.start_ms - q.end < GAP_MS) q.end = Math.max(q.end, l.end_ms);
    else out.push({ part: l.part, start: l.start_ms, end: l.end_ms });
  }
  return out;
}
/** `parts` 是每位歌手的聲部。 */
export function cardsOf(
  p: Prepared,
  parts: Part[],
  mode: Mode,
  end: number,
  rate = 1,
  start = 0,
): Cards {
  const all = parts.map((_, i) => i),
    of = (x: Part) => (x === 'all' ? all : all.filter((i) => parts[i] === x)),
    intro = introOf(p, end, rate, start),
    enter = start + 600 * rate,
    cards: Shown[] = [],
    next: Shown[] = [];
  if (!all.length) return { mode, cards, next };
  if (mode === 'solo') {
    const add = (from: number, to: number) => {
      const l = cards[cards.length - 1];
      if (l && from <= l.to + 1500 * rate) l.to = Math.max(l.to, to);
      else cards.push({ who: all, from, to });
    };
    add(enter, intro.big ? intro.to : start + 7000 * rate);
    let before = 0;
    for (const q of p.paragraphs) {
      if (q.end > start && q.start < end && q.start - before >= 10_000)
        add(Math.max(q.start - 3000, start ? enter : 0), q.start + 3500 * rate);
      before = q.end;
    }
    return { mode, cards, next };
  }
  // 歌名出現時先讓大家看到有誰
  if (intro.big) cards.push({ who: all, from: enter, to: intro.to });
  if (mode === 'group') {
    let last = cards[0];
    for (const q of p.paragraphs) {
      if (q.end <= start) continue;
      const from = Math.max(last ? start : enter, q.start - LEAD_MS),
        to = q.end + 1500;
      if (last && from - last.to < 3000) last.to = to;
      else cards.push((last = { who: all, from, to }));
    }
    if (!cards.length) cards.push({ who: all, from: enter, to: start + 7000 * rate });
    return { mode, cards, next };
  }
  const list = turns(p);
  list.forEach((x, i) => {
    const q = list[i - 1],
      n = list[i + 1],
      gap = (a: Turn | undefined, b: Turn | undefined) => !a || !b || b.start - a.end >= GAP_MS;
    const at = (a: Turn, b: Turn) =>
        b.start <= a.end ? b.start : Math.max(a.end, b.start - EARLY),
      from = gap(q, x) ? Math.max(0, x.start - LEAD_MS) : at(q, x),
      to = gap(x, n) ? x.end + EARLY : at(x, n),
      who = of(x.part);
    if (who.length && to > from) cards.push({ who, from, to });
    if (n && !gap(x, n)) {
      const w = of(n.part),
        a = Math.max(to - NEXT * rate, from + 700 * rate);
      if (w.length && to - a >= NEXT_MIN * rate) next.push({ who: w, from: a, to });
    }
  });
  if (start) {
    const late = (l: Shown[], least: number) =>
      l.map((c) => ({ ...c, from: Math.max(c.from, enter) })).filter((c) => c.to - c.from > least);
    return { mode, cards: late(cards, 0), next: late(next, NEXT_MIN * rate - 1) };
  }
  return { mode, cards, next };
}
export type Now = {
  who: number[];
  /** 進場 0–1 */ k: number;
  /** 退場後剩下的不透明度 */ alpha: number;
  /** 直接接著上一位時，被蓋過去的那張 */ over: number[] | null;
};
export function shownAt(list: Shown[], t: number, rate = 1): Now | null {
  const i = list.findIndex((c) => t >= c.from && t < c.to);
  if (i < 0) return null;
  const c = list[i],
    q = list[i - 1],
    n = list[i + 1],
    tied = n && n.from - c.to < 1,
    k = clamp((t - c.from) / (IN_MS * rate));
  return {
    who: c.who,
    k,
    alpha: tied ? 1 : ease((c.to - t) / (OUT_MS * rate)),
    over: q && c.from - q.to < 1 && k < 1 ? q.who : null,
  };
}
/** 這個聲部現在是不是在唱（或馬上要唱）。 */
export const singingAt = (p: Prepared, part: Part, t: number) =>
  p.lines.some(
    (l) =>
      !l.background &&
      (l.part === 'all' || part === 'all' || l.part === part) &&
      t >= l.start_ms - 500 &&
      t < l.end_ms + 200,
  );

/** 結尾成績從什麼時候開始。`last` 是最後一句結束的時間。尾奏很長時只用最後 10 秒；幾乎沒有尾奏時早一點出現，至少留 2.5 秒。 */
export function endFrom(last: number, end: number, rate = 1): number {
  const a = last + 1000 * rate,
    z = end - 4000 * rate;
  return Math.max(
    0,
    a <= z ? clamp(end - 10_000 * rate, a, z) : Math.min(last + 800 * rate, end - 2500 * rate),
  );
}

export type Mark = {
  at: number;
  judge: Judge;
  /** 連續第幾個 PERFECT */ run: number;
  /** 唱到這裡的分數 */ score: number;
};
/** 每句結束時的判定與分數。中途的分數是到目前為止的平均，最後會剛好等於正式的總分。 */
export function marksOf(score: ScoreResult | null | undefined, p: Prepared): Mark[] {
  if (!score?.lines.length) return [];
  const ends = new Map(p.chart.lines.map((l) => [l.id, l.end_ms])),
    list = score.lines
      .filter((l) => ends.has(l.line_id))
      .map((l) => ({ ...l, at: ends.get(l.line_id)! + 150 }))
      .sort((a, b) => a.at - b.at);
  const mean = list.reduce((a, l) => a + l.score, 0) / (list.length || 1);
  let sum = 0,
    run = 0;
  return list.map((l, i) => {
    sum += l.score;
    run = l.judge === 'perfect' ? run + 1 : 0;
    return {
      at: l.at,
      judge: l.judge,
      run,
      score: clamp(sum / (i + 1) + (score.total - mean) * ((i + 1) / list.length), 0, 100),
    };
  });
}
/** 正在顯示的分數；換一句時用 400 毫秒過渡。還沒唱完第一句時是 null。 */
export function scoreAt(m: Mark[], t: number, rate = 1): number | null {
  let i = -1;
  while (i + 1 < m.length && m[i + 1].at <= t) i++;
  if (i < 0) return null;
  const k = ease((t - m[i].at) / (400 * rate)),
    before = m[i - 1]?.score ?? m[i].score;
  return before + (m[i].score - before) * k;
}
