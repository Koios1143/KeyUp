import type { Chart, LyricConflict } from '@/lib/api/types';

/**
 * Unsaved changes are kept on this device. `base` is the fingerprint of the server version when
 * editing started.
 */
export type Draft = { v: 1; base: string; at: number; chart: Chart; conflicts: LyricConflict[] };
const key = (id: string) => `kara_draft:${id}`;
export function readDraft(id: string): Draft | null {
  try {
    const d = JSON.parse(localStorage.getItem(key(id)) ?? 'null') as Draft | null;
    return d?.v === 1 && Array.isArray(d.chart?.lines) && Array.isArray(d.chart?.notes) ? d : null;
  } catch {
    return null;
  }
}
/** Returns false when there is not enough space. */
export function writeDraft(id: string, d: Omit<Draft, 'v' | 'at'>): boolean {
  try {
    localStorage.setItem(key(id), JSON.stringify({ v: 1, at: Date.now(), ...d } satisfies Draft));
    return true;
  } catch {
    return false;
  }
}
export function dropDraft(id: string) {
  try {
    localStorage.removeItem(key(id));
  } catch {
    /* Ignore */
  }
}

/**
 * Fingerprint of the chart content (cyrb53). Used to detect that someone else has saved a newer
 * version when the server has no version check.
 */
export function fingerprint(c: Chart): string {
  const norm = JSON.stringify([
    c.version,
    c.offset_ms,
    c.beats_ms,
    c.lines.map((l) => [
      l.id,
      l.start_ms,
      l.end_ms,
      l.part,
      l.background,
      l.spoken ?? null,
      l.origin,
      Object.entries(l.translations).sort(([a], [b]) => (a < b ? -1 : 1)),
      l.tokens.map((t) => [t.text, t.start_ms, t.end_ms, t.ruby ?? null, t.roman ?? null]),
    ]),
    c.notes.map((n) => [
      n.start_ms,
      n.end_ms,
      Math.round(n.midi * 100),
      n.part,
      n.line ?? null,
      n.token ?? null,
    ]),
  ]);
  let a = 0xdeadbeef,
    b = 0x41c6ce57;
  for (let i = 0; i < norm.length; i++) {
    const x = norm.charCodeAt(i);
    a = Math.imul(a ^ x, 2654435761);
    b = Math.imul(b ^ x, 1597334677);
  }
  a = Math.imul(a ^ (a >>> 16), 2246822507) ^ Math.imul(b ^ (b >>> 13), 3266489909);
  b = Math.imul(b ^ (b >>> 16), 2246822507) ^ Math.imul(a ^ (a >>> 13), 3266489909);
  return (4294967296 * (2097151 & b) + (a >>> 0)).toString(36);
}
