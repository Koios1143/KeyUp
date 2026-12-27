/**
 * Relay: write "who sings which line" into the chart, so lyrics, pitch and scoring afterwards treat
 * it like a song with parts.
 */
import type { Chart, Part } from '@/lib/api/types';

/** A relay has at most 8 people, in the order they joined. */
export const EACH: readonly Part[] = ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h'];
const partOf = (c: string): Part | null =>
  c === '*' ? 'all' : (EACH as readonly string[]).includes(c) ? (c as Part) : null;

/**
 * `plan` has one character per line, in the same order as `Chart.lines`; `*` means everyone.
 * Returns the original chart when there is no assignment, the length differs or a character is
 * unknown. Same as `relay_chart` in crates/kara-core/src/relay.rs.
 */
export function applyPlan(c: Chart, plan: string | null | undefined): Chart {
  const who = [...(plan ?? '')].map(partOf);
  if (!who.length || who.length !== c.lines.length || who.includes(null)) return c;
  // Notes that match no word count toward the line nearest in time
  const near = (ms: number) => c.lines.findIndex((l) => !l.background && ms < l.end_ms);
  return {
    ...c,
    lines: c.lines.map((l, i) => ({ ...l, part: who[i]! })),
    notes: c.notes.map((n) => {
      const p = who[n.line ?? near(n.start_ms)];
      return p ? { ...n, part: p } : n;
    }),
  };
}
