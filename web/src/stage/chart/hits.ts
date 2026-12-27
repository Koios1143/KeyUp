import type { Note, Part, PitchFrame, Technique, TechniqueHit } from '@/lib/api/types';
import { noteNear, visibleNotes, type Prepared } from './prepare';

/** 誤差（半音）→ 0–1 的準確度，只用來決定音符上色，不是正式分數。 */
export const credit = (semitones: number) => {
  const c = Math.abs(semitones);
  return c <= 0.5 ? 1 : Math.max(0, 1.5 - c);
};

/** 決定要把歌聲移幾個八度畫在譜上。唱得高或低一個八度都算對，但不能每一格亂跳，所以要連續一段時間才換。 */
export class OctaveFold {
  octave = 0;
  /** 覺得該換八度，但還沒確定 */ get unsure() {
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
    // 只差一點點就在分界上時不換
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

/** 演唱時顯示的技巧。長音幾乎每句都有，只在成績裡列出。 */
export const SHOWN = ['vibrato', 'scoop', 'kobushi', 'fall'] as const satisfies Technique[];
export type Shown = (typeof SHOWN)[number];
export type Mark = { kind: Shown; a: number; b: number; /** 知道的時候唱到哪裡 */ at: number };
export type Hit = { a: number; b: number; c: number };
export type TrailPoint = { t: number; /** 已折到譜面八度並扣掉移調；NaN 為沒唱 */ m: number };
/** 歌聲連續這麼久才畫出來；更短的多半是雜音或一時聽錯八度。畫出來時從頭補上，不會少一截。 */
const SURE = 30;
/** 一位歌手的即時軌跡與每個音的命中區段。重唱同一段時會覆寫。 */
export class Track {
  readonly hits = new Map<Note, Hit[]>();
  readonly trail: TrailPoint[] = [];
  /** 唱到現在的技巧，依時間排列 */ marks: Mark[] = [];
  last = NaN;
  private fold = new OctaveFold();
  private ref: number | null = null;
  /** 正在唱的這一段：起點、上一格，和還沒畫出來的點 */ private run: {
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
  /** 一個人唱全部的句子時，這個音沒唱到是因為在唱同時的另一句。這樣不算沒唱到。 */
  elsewhere(n: Note): boolean {
    const r = this.scorePart === 'all' ? this.chart.rivals.get(n) : undefined;
    if (!r) return false;
    const sung = (l: Note[]) =>
        l.reduce((a, x) => (this.hits.get(x) ?? []).reduce((s, h) => s + (h.b - h.a) * h.c, a), 0),
      own = sung(r.own);
    return r.others.some((o) => sung(o) > own);
  }
  /** 音高突然跳開又馬上回來的幾格不畫，免得譜面最上面和最下面出現碎點。 */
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
  /** 記下偵測到的技巧。同一次可能收到兩遍，判斷方式和 kara-dsp 相同。 */
  mark(hits: TechniqueHit[]) {
    for (const h of hits) {
      const kind = SHOWN.find((k) => k === h.kind);
      if (!kind || this.marks.some((m) => m.kind === kind && Math.abs(m.a - h.start_ms) < 120))
        continue;
      this.marks.push({ kind, a: h.start_ms, b: h.end_ms, at: Math.max(h.end_ms, this.last || 0) });
      this.marks.sort((x, y) => x.a - y.a);
    }
  }
  /** 位置跳回去：之後的命中要重新唱，之前的保留。 */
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
