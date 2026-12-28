/** Whose turn it is in relay singing. Times are song milliseconds, chart offset included. */
import type { Chart, LiveScore, Part } from '@/lib/api/types';

/** Consecutive lines by the same person are merged into one turn. */
export type Turn = { part: Part; start: number; end: number };
export function turnsOf(c: Pick<Chart, 'lines' | 'offset_ms'>): Turn[] {
  const out: Turn[] = [],
    off = c.offset_ms ?? 0;
  for (const l of c.lines) {
    if (l.background) continue;
    const last = out[out.length - 1],
      start = l.start_ms + off,
      end = l.end_ms + off;
    if (last && last.part === l.part) last.end = Math.max(last.end, end);
    else out.push({ part: l.part, start, end });
  }
  return out;
}
/** The current turn; the first one before it starts. -1 when there are no lyrics. */
export function turnAt(turns: Turn[], ms: number): number {
  let i = turns.length ? 0 : -1;
  while (i >= 0 && turns[i + 1] && turns[i + 1].start <= ms) i++;
  return i;
}
/** Who is singing now, who is next, and how many milliseconds remain. The last turn has no next. */
export function nowAndNext(
  turns: Turn[],
  ms: number,
): { now: Turn; next: Turn | null; left: number } | null {
  const i = turnAt(turns, ms);
  if (i < 0) return null;
  const next = turns[i + 1] ?? null;
  return { now: turns[i], next, left: next ? next.start - ms : 0 };
}
/**
 * When this person next starts singing; null when it is already their turn. Sections sung together
 * with everyone count as theirs too.
 */
export function myNext(turns: Turn[], ms: number, mine: Part): number | null {
  const is = (t: Turn) => t.part === mine || t.part === 'all',
    i = turnAt(turns, ms);
  if (i < 0 || (is(turns[i]) && ms >= turns[i].start && ms < turns[i].end)) return null;
  return turns.find((t, k) => k >= i && t.start > ms && is(t))?.start ?? null;
}

/** Starting early and finishing slightly late both count as part of your own line. */
const BEFORE = 600,
  AFTER = 700;
/**
 * Whether to draw this person's voice at this time in a relay. The microphone of someone whose turn
 * it is not often picks up others.
 */
export const onTurn = (turns: readonly Turn[], part: Part, ms: number) =>
  !turns.length ||
  part === 'all' ||
  turns.some(
    (t) => (t.part === part || t.part === 'all') && ms >= t.start - BEFORE && ms <= t.end + AFTER,
  );

type Timed = { start_ms: number; end_ms: number; part: Part; background?: boolean };
/**
 * One microphone passed around: among `parts`, whose line is nearest to this time. The same
 * judgement as the native engine. `t` is chart time.
 */
export function whoseTurn(
  c: { lines: readonly Timed[]; notes: readonly Timed[] } | null,
  parts: readonly Part[],
  t: number,
): Part {
  let best = parts[0],
    near = Infinity;
  if (!c || parts.length < 2) return best;
  for (const list of [c.lines, c.notes])
    for (const x of list) {
      if (x.background || !parts.includes(x.part)) continue;
      const d = Math.max(x.start_ms - t, t - x.end_ms, 0);
      if (d < near) {
        near = d;
        best = x.part;
        if (!d && list === c.lines) return best;
      }
    }
  return best;
}

/**
 * Team total score: each person's score weighted by the length of notes they have sung so far, with
 * unison parts counted for everyone. null when nobody has a score.
 */
export function teamScore(
  live: Partial<Record<Part, Pick<LiveScore, 'total'>>>,
  notes: readonly Pick<Timed, 'start_ms' | 'end_ms' | 'part'>[],
  parts: readonly Part[],
  until = Infinity,
): number | null {
  const len = new Map<Part, number>();
  for (const n of notes)
    if (n.start_ms < until) len.set(n.part, (len.get(n.part) ?? 0) + n.end_ms - n.start_ms);
  let sum = 0,
    all = 0;
  for (const p of parts) {
    const s = live[p];
    if (!s) continue;
    const w = (len.get(p) ?? 0) + (len.get('all') ?? 0);
    sum += s.total * w;
    all += w;
  }
  return all > 0 ? sum / all : null;
}
