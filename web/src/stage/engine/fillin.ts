import type { Chart, Part } from '@/lib/api/types';

/** 句子到了卻沒人唱時，由原唱補上。規則與 kara-audio/fillin.rs 相同。 */
const PATIENCE = 480,
  CONFIRM = 60,
  ATTACK = 90,
  RELEASE = 170,
  JOIN = 350;
export const PARTS: Part[] = ['a', 'b', 'c', 'd', 'all'];
type Phrase = { a: number; b: number; part: Part };
type Watch = { absent: boolean; sang: number; silent: number };
export class FillIn {
  private phrases: Phrase[] = [];
  private watch = new Map<Part, Watch>(
    PARTS.map((p) => [p, { absent: false, sang: 0, silent: 0 }]),
  );
  level = 0;
  constructor(chart: Chart | null) {
    if (!chart) return;
    const spans: Phrase[] = chart.notes.length
      ? chart.notes.map((n) => ({ a: n.start_ms, b: n.end_ms, part: n.part }))
      : chart.lines
          .filter((l) => !l.background)
          .flatMap((l) => l.tokens.map((k) => ({ a: k.start_ms, b: k.end_ms, part: l.part })));
    for (const p of PARTS) {
      let last: Phrase | null = null;
      for (const s of spans.filter((x) => x.part === p && x.b > x.a).sort((x, y) => x.a - y.a))
        if (last && s.a <= last.b + JOIN) last.b = Math.max(last.b, s.b);
        else this.phrases.push((last = { ...s }));
    }
    this.phrases.sort((x, y) => x.a - y.a);
  }
  /** voiced 回傳 null 表示這個分部沒有麥克風，一律補唱。回傳 0–1 的補唱程度。 */
  update(pos: number, dt: number, voiced: (p: Part) => boolean | null): number {
    const active = this.phrases.filter((p) => p.a <= pos && pos < p.b);
    for (const p of PARTS) {
      const v = voiced(p),
        w = this.watch.get(p)!;
      if (v === null) {
        w.absent = true;
        w.sang = w.silent = 0;
      } else if (v) {
        w.sang += dt;
        if (w.sang >= CONFIRM) {
          w.absent = false;
          w.silent = 0;
        }
      } else {
        w.sang = 0;
        if (active.some((x) => x.part === p)) w.silent += dt;
        if (w.silent >= PATIENCE) w.absent = true;
      }
    }
    const next = active.length ? null : this.phrases.find((p) => p.a > pos),
      want = active.length
        ? active.some((p) => this.watch.get(p.part)!.absent)
        : !!next && this.watch.get(next.part)!.absent;
    this.level += ((want ? 1 : 0) - this.level) * (1 - Math.exp(-dt / (want ? ATTACK : RELEASE)));
    return this.level;
  }
}
