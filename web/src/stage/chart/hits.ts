import type { Note, Part, PitchFrame, Technique, TechniqueHit } from '@/lib/api/types';
import { noteNear, visibleNotes, type Prepared } from './prepare';

/** Error (semitones) → accuracy from 0 to 1, used only to color notes, not the official score. */
export const credit = (semitones: number) => {
  const c = Math.abs(semitones);
  return c <= 0.5 ? 1 : Math.max(0, 1.5 - c);
};

/**
 * Decides how many octaves to shift the singing when drawing it on the pitch guide. Singing an
 * octave higher or lower counts as correct, but it must not jump every frame, so it changes only
 * after holding for a while.
 */
export class OctaveFold {
  octave = 0;
  /** An octave change seems due but is not yet certain */
  get unsure() {
    return this.held > 0;
  }
  private want = 0;
  private held = 0;
  private started = false;
  push(midi: number, ref: number, dt: number): number {
    const o = Math.round((ref - midi) / 12);
    if (!this.started) {
      this.started = true;
      this.octave = o;
    }
    // Do not change when it is only marginally past the boundary.
    if (o !== this.octave && Math.abs(midi + this.octave * 12 - ref) > 7) {
      if (o === this.want) this.held += dt;
      else {
        this.want = o;
        this.held = dt;
      }
      if (this.held >= 120) {
        this.octave = o;
        this.held = 0;
      }
    } else this.held = 0;
    return midi + this.octave * 12;
  }
  reset() {
    this.started = false;
    this.held = 0;
  }
}

/**
 * Techniques shown while singing. Sustained notes occur in almost every line, so they are listed
 * only in the results.
 */
export const SHOWN = ['vibrato', 'scoop', 'kobushi', 'fall'] as const satisfies Technique[];
export type Shown = (typeof SHOWN)[number];
export type Mark = {
  kind: Shown;
  a: number;
  b: number;
  /** Where the singing is, when known */
  at: number;
};
export type Hit = { a: number; b: number; c: number };
export type TrailPoint = {
  t: number;
  /** Folded to the chart's octave with the key change removed; NaN where nothing was sung */
  m: number;
};
/**
 * The singing is drawn only after it has lasted this long; anything shorter is mostly noise or a
 * momentary octave error. Once drawn, it is filled in from the start, so nothing is missing.
 */
const SURE = 30;
/**
 * One singer's live trace and the hit ranges of each note. Singing the same passage again
 * overwrites them.
 */
export class Track {
  readonly hits = new Map<Note, Hit[]>();
  readonly trail: TrailPoint[] = [];
  /** Techniques sung so far, ordered by time */
  marks: Mark[] = [];
  last = NaN;
  private fold = new OctaveFold();
  private ref: number | null = null;
  /** The stretch being sung: its start, the previous frame, and the points not yet drawn */
  private run: {
    from: number;
    t: number;
    raw: number;
    wait: { p: TrailPoint; raw: number }[];
  } | null = null;
  constructor(
    readonly part: Part,
    readonly scorePart: Part,
    private readonly chart: Prepared,
  ) {}
  push(frames: PitchFrame[], key: number) {
    for (const f of frames) {
      const prev = this.last,
        dt = f.t_ms - prev;
      if (dt < -30 || dt > 600) this.clearFrom(f.t_ms);
      const gap = Number.isFinite(dt) && dt > 0 && dt < 60 ? dt : 10;
      this.last = f.t_ms;
      const midi = f.midi == null || f.confidence < 0.2 ? NaN : f.midi - key,
        near = noteNear(this.chart, f.t_ms, this.scorePart, 400, midi);
      if (near) this.ref = near.midi;
      const said = !near && this.chart.said.some(([a, b]) => f.t_ms >= a && f.t_ms <= b);
      const m = Number.isNaN(midi)
        ? NaN
        : this.ref === null
          ? midi
          : this.fold.push(midi, this.ref, gap);
      const point: TrailPoint = { t: f.t_ms, m: NaN };
      this.trail.push(point);
      if (!Number.isNaN(m) && !said) this.settle(point, midi, gap);
      if (this.trail.length > 900) this.trail.splice(0, 300);
      if (Number.isNaN(m)) continue;
      const [i, j] = visibleNotes(this.chart, f.t_ms, f.t_ms);
      for (let k = i; k < j; k++) {
        const n = this.chart.notes[k];
        if (
          f.t_ms < n.start_ms ||
          f.t_ms >= n.end_ms ||
          (this.scorePart !== 'all' && n.part !== 'all' && n.part !== this.scorePart)
        )
          continue;
        const c = credit(m - n.midi);
        if (c < 0.3) continue;
        const a = Math.max(n.start_ms, f.t_ms - gap),
          list = this.hits.get(n),
          l = list?.[list.length - 1];
        if (l && a - l.b < 35 && Math.abs(l.c - c) < 0.25) l.b = f.t_ms;
        else if (list) list.push({ a, b: f.t_ms, c });
        else this.hits.set(n, [{ a, b: f.t_ms, c }]);
      }
    }
  }
  /**
   * When one person sings all lines, this note was missed because they were singing the other
   * simultaneous line. It does not count as missed.
   */
  elsewhere(n: Note): boolean {
    const r = this.scorePart === 'all' ? this.chart.rivals.get(n) : undefined;
    if (!r) return false;
    const sung = (l: Note[]) =>
        l.reduce((a, x) => (this.hits.get(x) ?? []).reduce((s, h) => s + (h.b - h.a) * h.c, a), 0),
      own = sung(r.own);
    return r.others.some((o) => sung(o) > own);
  }
  /**
   * A few frames where the pitch suddenly jumps away and right back are not drawn, to avoid specks
   * at the top and bottom of the pitch guide.
   */
  private settle(p: TrailPoint, raw: number, gap: number) {
    let r = this.run;
    if (!r || p.t - r.t > Math.max(60, gap * 2) || Math.abs(raw - r.raw) > 5)
      this.run = r = { from: p.t - gap, t: p.t, raw, wait: [] };
    r.t = p.t;
    r.raw = raw;
    r.wait.push({ p, raw });
    if (p.t - r.from < SURE || this.fold.unsure) return;
    const up = this.ref === null ? 0 : this.fold.octave * 12;
    for (const w of r.wait) w.p.m = w.raw + up;
    r.wait.length = 0;
  }
  /**
   * Record the detected techniques. The same one may arrive twice; it is matched the same way as in
   * kara-dsp.
   */
  mark(hits: TechniqueHit[]) {
    for (const h of hits) {
      const kind = SHOWN.find((k) => k === h.kind);
      if (!kind || this.marks.some((m) => m.kind === kind && Math.abs(m.a - h.start_ms) < 120))
        continue;
      this.marks.push({ kind, a: h.start_ms, b: h.end_ms, at: Math.max(h.end_ms, this.last || 0) });
      this.marks.sort((x, y) => x.a - y.a);
    }
  }
  /** The position jumped back: hits after it must be sung again, earlier ones are kept. */
  clearFrom(t: number) {
    this.marks = this.marks.filter((m) => m.b < t);
    for (const [n, h] of this.hits)
      if (n.end_ms > t) {
        const keep = h.filter((x) => x.b <= t);
        if (keep.length) this.hits.set(n, keep);
        else this.hits.delete(n);
      }
    this.trail.length = 0;
    this.fold.reset();
    this.ref = null;
    this.run = null;
  }
}
