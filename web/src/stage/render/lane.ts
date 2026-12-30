import type { Judge, Note, Part, PitchPrefs } from '@/lib/api/types';
import type { Hit, Track } from '../chart/hits';
import { noteNear, paragraphAt, visibleNotes, type Prepared } from '../chart/prepare';
import { feel, type Feel } from './feel';
import { PLAIN, type Draw } from '@/lib/skin/overlay';
import { picture, within } from '@/lib/skin/pictures';
import { halves } from './colors';
import { drawMark } from './techniques';

export type LaneOptions = {
  prefs: PitchPrefs;
  colors: Record<Part, string>;
  solo: boolean;
  stack: string;
  /** Write the words on the notes */
  words: boolean;
  judges: Record<Judge, string>;
  scale: number;
  /** No moving feedback, keeping only color and brightness */
  still?: boolean;
  /** Relay: only one person sings at a time, so everything is drawn in one row */
  single?: boolean;
  /**
   * Watching many people: stacked in one row, drawing only each person's singing line without
   * filling the notes
   */
  crowd?: boolean;
  /** The skin's colors and judgement images */
  draw?: Draw;
};
export type Flash = {
  part: Part;
  text: string;
  at: number;
  judge: Judge | null;
  /** Which consecutive PERFECT this is */
  run: number;
};
type Row = { y: number; h: number; tracks: Track[]; part: Part | null; low: number; high: number };
/**
 * Position of the playhead as a fraction of the screen width. The left is reserved for what was
 * just sung.
 */
const HEAD = 0.27,
  TAIL_MS = 1100;
/** How long a judgement stays, and the text height of each grade. */
const LIFE = 1200,
  SIZE: Record<Judge, number> = { perfect: 27, great: 22, good: 19, miss: 17 };
/** Opacity of notes not yet sung. */
const IDLE = 0.72;
/**
 * How much thicker the sung part is than the unsung. Even with white only, what has been sung must
 * be visible at a glance.
 */
const FULL = 1.55;
/**
 * Soft dark outline: three layers from outer to inner [extra width, opacity]. Legible on bright
 * pictures from three meters away, without the costly shadowBlur.
 */
const HALO = [
  [9, 0.1],
  [5.4, 0.16],
  [2.6, 0.36],
] as const;

/**
 * A soft shadow as a bitmap, `rx` and `ry` from its middle to its edges. As with the lyrics, it is
 * not computed on the GPU: there WebKit occasionally mixes leftover graphics memory into a blur,
 * which shows as black blocks around the text.
 */
function shade(
  rx: number,
  ry: number,
  size: number,
  blurs: number[],
  draw: (d: CanvasRenderingContext2D) => void,
): HTMLCanvasElement {
  const c = document.createElement('canvas'),
    k = Math.min(1, 40 / size);
  c.width = Math.ceil(rx * 2 * k);
  c.height = Math.ceil(ry * 2 * k);
  const d = c.getContext('2d', { willReadFrequently: true })!;
  // Only the shadow lands inside the bitmap; the text itself is drawn to the left of it.
  d.translate(-c.width * 1.5, c.height / 2);
  d.scale(k, k);
  d.shadowColor = 'rgba(0,0,0,.62)';
  d.shadowOffsetX = c.width * 2;
  d.shadowOffsetY = size * 0.03 * k;
  for (const b of blurs) {
    d.shadowBlur = size * b * k;
    draw(d);
  }
  return c;
}

/** The pitch guide. By default just thin lines and the dots representing the singing. */
export class LaneView {
  private g: CanvasRenderingContext2D;
  private w = 0;
  private h = 0;
  private dpr = 1;
  private p: Prepared | null = null;
  private o: LaneOptions | null = null;
  private rows: Row[] = [];
  private words = new Map<Note, string>();
  /** Shadows of the judgements on screen, so that each is computed only once */
  private shades = new Map<string, HTMLCanvasElement>();
  private em = Infinity;
  private flashes: Flash[] = [];
  private fade: [CanvasGradient, CanvasGradient] | null = null;
  private blank = true;
  private lastT = NaN;
  private still = 0;
  private ghost: { t: number; m: number }[] = [];
  private grip = new Map<Part, number>();
  private runs = new Map<Part, number>();
  private up = 0;
  private d: Draw = PLAIN;
  constructor(private canvas: HTMLCanvasElement) {
    this.g = canvas.getContext('2d')!;
  }
  resize(w: number, h: number, dpr: number) {
    const W = Math.round(w * dpr),
      H = Math.round(h * dpr);
    if (W === this.canvas.width && H === this.canvas.height) return;
    this.canvas.width = W;
    this.canvas.height = H;
    this.w = W;
    this.h = H;
    this.dpr = dpr;
    const e = W * 0.12,
      l = this.g.createLinearGradient(0, 0, e, 0),
      r = this.g.createLinearGradient(W - e, 0, W, 0);
    for (const [g, a, b] of [
      [l, 1, 0],
      [r, 0, 1],
    ] as const) {
      g.addColorStop(0, `rgba(0,0,0,${a})`);
      g.addColorStop(1, `rgba(0,0,0,${b})`);
    }
    this.fade = [l, r];
  }
  set(p: Prepared | null, tracks: Track[], o: LaneOptions) {
    const fresh = p !== this.p;
    this.p = p;
    this.o = o;
    this.d = o.draw ?? PLAIN;
    this.still = 0;
    if (fresh) {
      this.flashes = [];
      this.ghost = [];
      this.runs.clear();
    }
    // Split into several rows only when two people sing different notes at once, or with three or
    // more; otherwise stacking them in one row makes comparison easier.
    const split =
        !o.single && !o.crowd && (tracks.length > 2 || (tracks.length === 2 && !!p?.overlapping)),
      n = split ? tracks.length : 1,
      old = this.rows;
    this.rows = Array.from({ length: n }, (_, i) => ({
      y: i / n,
      h: 1 / n,
      tracks: split ? [tracks[i]] : tracks,
      part: split ? tracks[i].scorePart : null,
      low: (!fresh && old[i]?.low) || 0,
      high: (!fresh && old[i]?.high) || 0,
    }));
    this.words.clear();
    if (p && o.words) {
      const seen = new Set<string>();
      for (const n of p.notes) {
        const k =
          n.line != null && n.token != null
            ? p.chart.lines[n.line]?.tokens[n.token]
            : p.lines
                .flatMap((l) => l.tokens)
                .find((t) => t.start_ms <= n.start_ms + 20 && t.end_ms > n.start_ms + 20);
        if (!k) continue;
        const id = `${k.start_ms}:${k.text}`;
        if (seen.has(id)) continue;
        seen.add(id);
        this.words.set(n, k.text.trim());
      }
      // The text size is based on "most words do not touch the next one"; for roughly how many
      // milliseconds each word is wide, take a low decile.
      const all = [...this.words],
        room = all
          .flatMap(([n, s], i) => {
            const next = all[i + 1]?.[0];
            if (!next || next.start_ms <= n.start_ms) return [];
            const em = [...s].reduce((a, c) => a + (c > '\u2e80' ? 1 : 0.56), 0.1);
            return [(next.start_ms - n.start_ms) / em];
          })
          .sort((a, b) => a - b);
      this.em = room[Math.floor(room.length * 0.1)] ?? Infinity;
    }
  }
  /**
   * The judgement at the end of each line. Poorly sung lines only break the streak and show nothing
   * on screen.
   */
  judged(part: Part, judge: Judge) {
    const run = judge === 'perfect' ? (this.runs.get(part) ?? 0) + 1 : 0;
    this.runs.set(part, run);
    if (judge !== 'miss' && this.o)
      this.put({ part, text: this.o.judges[judge], at: performance.now(), judge, run });
  }
  /**
   * Set the judgements on screen directly, without accumulating. Video export computes them from
   * time, so the same frame is identical every time.
   */
  show(list: Flash[]) {
    this.flashes = list;
  }
  private put(x: Flash) {
    this.flashes = [...this.flashes.filter((f) => f.part !== x.part), x];
  }
  /** The singing of the previous pass, left on screen during practice. */
  setGhost(points: { t: number; m: number }[]) {
    this.ghost = points;
    this.still = 0;
  }
  /** `now` is the clock for judgement animations. */
  draw(t: number, dt: number, now = performance.now()) {
    const { g, p, o, w, h } = this;
    if (!p || !o || o.prefs.style === 'off' || !w || (!p.notes.length && !this.flashes.length)) {
      if (!this.blank) {
        g.clearRect(0, 0, w, h);
        this.blank = true;
      }
      return;
    }
    if (t === this.lastT && !this.flashes.length) {
      if (++this.still > 90) return;
    } else this.still = 0;
    this.lastT = t; // While paused, stop once drawing has settled.
    g.setTransform(1, 0, 0, 1, 0, 0);
    g.clearRect(0, 0, w, h);
    this.blank = false;
    const ms = (w * (1 - HEAD)) / (Math.max(1.5, o.prefs.seconds_ahead) * 1000),
      x0 = w * HEAD,
      X = (a: number) => x0 + (a - t) * ms,
      u = this.dpr * o.scale,
      [i, j] = visibleNotes(p, t - x0 / ms - 200, t + (w - x0) / ms + 200),
      vis = p.notes.slice(i, j).filter((n) => X(n.end_ms) > -30);
    const para = paragraphAt(p, t);
    g.lineCap = g.lineJoin = 'round';
    for (const row of this.rows) {
      if (para) {
        const k = row.high ? 1 - Math.exp(-dt / 420) : 1;
        row.low += (para.low - row.low) * k;
        row.high += (para.high - row.high) * k;
      }
      const y0 = row.y * h,
        H = row.h * h,
        pad = H * (o.words ? 0.2 : 0.14),
        Y = (m: number) => y0 + H - pad - ((m - row.low) / (row.high - row.low)) * (H - 2 * pad),
        th =
          (o.prefs.style === 'bars' ? Math.min(15, (H / u) * 0.07) : o.words ? 5.6 : 4.6) *
          u *
          this.d.noteWidth,
        notes =
          row.part && row.part !== 'all'
            ? vis.filter((n) => n.part === row.part || n.part === 'all')
            : vis;
      if (o.prefs.show_grid) this.grid(p, t, X, Y, row, y0, H, u);
      if (o.prefs.show_start && p.notes.length) this.head(x0, y0, H, u);
      this.notes(notes, row, X, Y, th, u, t);
      if (o.words) this.labels(notes, t, X, Y, th, u, H);
      if (this.ghost.length && row.tracks[0])
        this.line(this.ghost, X, Y, o.colors[row.tracks[0].part], 2.6 * u, 0.5);
      for (const k of row.tracks) this.trail(k, t, X, Y, y0, H, u, row.tracks.length > 1);
      if (!o.crowd || row.tracks.length < 3) this.sung(notes, row, X, Y, th, u, t);
      this.dots(row, t, dt, x0, X, Y, y0, H, u);
      if (o.prefs.show_techniques) this.marks(row, t, X, Y, y0, H, u);
    }
    // The fade at both sides is done directly on the canvas, which is cheaper than a CSS mask.
    if (this.fade) {
      g.globalCompositeOperation = 'destination-out';
      g.fillStyle = this.fade[0];
      g.fillRect(0, 0, w * 0.12, h);
      g.fillStyle = this.fade[1];
      g.fillRect(w * 0.88, 0, w * 0.12, h);
      g.globalCompositeOperation = 'source-over';
    }
    if (o.prefs.show_judge) this.judge(x0, u, now);
  }
  /**
   * Horizontal lines are a whole tone apart so the spacing is consistent; vertical lines are beats.
   */
  private grid(
    p: Prepared,
    t: number,
    X: (t: number) => number,
    Y: (m: number) => number,
    r: Row,
    y0: number,
    H: number,
    u: number,
  ) {
    const g = this.g;
    g.globalAlpha = 0.13;
    g.strokeStyle = '#fff';
    g.lineWidth = Math.max(1, u * 0.75);
    g.beginPath();
    for (let m = Math.ceil(r.low); m <= r.high; m++)
      if (m % 2 === 0) {
        const y = Math.round(Y(m)) + 0.5;
        g.moveTo(0, y);
        g.lineTo(this.w, y);
      }
    for (const b of p.chart.beats_ms) {
      const x = X(b);
      if (x > 0 && x < this.w) {
        g.moveTo(Math.round(x) + 0.5, y0 + H * 0.06);
        g.lineTo(Math.round(x) + 0.5, y0 + H * 0.94);
      } else if (b > t && x > this.w) break;
    }
    g.stroke();
    g.globalAlpha = 1;
  }
  /** The vertical playhead line: singing starts when a note touches it. */
  private head(x0: number, y0: number, H: number, u: number) {
    const g = this.g,
      w = 2 * u;
    g.beginPath();
    g.moveTo(x0, y0 + H * 0.06);
    g.lineTo(x0, y0 + H * 0.94);
    this.halo(w, u * 0.6);
    g.globalAlpha = 0.6;
    g.strokeStyle = '#fff';
    g.lineWidth = w;
    g.stroke();
    g.globalAlpha = 1;
  }
  /** Stroke a dark outline around the current path. w is the width of the line itself. */
  private halo(w: number, u: number) {
    const g = this.g;
    g.strokeStyle = '#000';
    for (const [add, a] of HALO) {
      g.globalAlpha = a;
      g.lineWidth = w + add * u;
      g.stroke();
    }
    g.globalAlpha = 1;
  }
  private notes(
    ns: Note[],
    row: Row,
    X: (t: number) => number,
    Y: (m: number) => number,
    th: number,
    u: number,
    t: number,
  ) {
    const g = this.g,
      o = this.o!,
      st = o.prefs.style,
      /** When nobody has a microphone open, do not treat notes as missed */
      voices = row.tracks.filter((k) => k.trail.some((x) => !Number.isNaN(x.m))),
      lost = (n: Note) =>
        voices.length
          ? Math.min(
              ...voices.map((k) => {
                const m = feel(n, k.hits.get(n), t).miss;
                return m && k.elsewhere(n) ? 0 : m;
              }),
            )
          : 0,
      base = this.d.note ?? '#fff',
      hue = (n: Note) =>
        o.solo || row.part ? base : n.part === 'all' ? o.colors.all : o.colors[n.part];
    if (st === 'dots') {
      for (const n of ns) {
        const w = X(n.end_ms) - X(n.start_ms),
          k = Math.max(1, Math.round(w / (11 * u))),
          y = Y(n.midi);
        for (let i = 0; i < k; i++) {
          const at = n.start_ms + ((i + 0.5) / k) * (n.end_ms - n.start_ms);
          let c = 0,
            co = hue(n);
          g.fillStyle = '#000';
          for (const [add, a] of HALO) {
            g.globalAlpha = a;
            g.beginPath();
            g.arc(X(at), y, 2.8 * u + (add * u) / 2, 0, 7);
            g.fill();
          }
          for (const tr of row.tracks) {
            const q = tr.hits.get(n)?.find((h) => at >= h.a - 12 && at <= h.b + 12);
            if (q && q.c >= c) {
              c = q.c;
              co = o.colors[tr.part];
            }
          }
          g.globalAlpha = (IDLE + (1 - IDLE) * c) * (c ? 1 : 1 - 0.5 * lost(n));
          g.fillStyle = co;
          g.beginPath();
          g.arc(X(at), y, (2.8 + c * 1.7) * u, 0, 7);
          g.fill();
        }
      }
      g.globalAlpha = 1;
      return;
    }
    if (st === 'curve') {
      // Adjacent notes are joined into one smooth curve; the hit parts are redrawn once with
      // clipping.
      const runs: Note[][] = [];
      for (const n of ns) {
        const r = runs[runs.length - 1],
          q = r?.[r.length - 1];
        if (q && n.start_ms - q.end_ms < 260 && n.part === q.part) r.push(n);
        else runs.push([n]);
      }
      const path = () => {
        g.beginPath();
        for (const r of runs)
          r.forEach((n, i) => {
            const a = X(n.start_ms),
              b = X(n.end_ms),
              e = Math.min(13 * u, (b - a) * 0.35);
            if (!i) g.moveTo(a, Y(n.midi));
            else
              g.bezierCurveTo(
                a - e * 0.1,
                Y(r[i - 1].midi),
                a - e * 0.1,
                Y(n.midi),
                a + e,
                Y(n.midi),
              );
            g.lineTo(i < r.length - 1 ? b - e : b, Y(n.midi));
          });
      };
      path();
      this.halo(th * 0.85, u);
      g.globalAlpha = IDLE;
      g.strokeStyle = base;
      g.lineWidth = th * 0.85;
      g.stroke();
      for (const tr of [...row.tracks].reverse()) {
        g.save();
        g.beginPath();
        let any = false;
        for (const n of ns)
          for (const h of tr.hits.get(n) ?? [])
            if (h.c > 0.35) {
              g.rect(X(h.a) - 0.5, 0, X(h.b) - X(h.a) + 1, this.h);
              any = true;
            }
        if (any) {
          g.clip();
          g.globalAlpha = 1;
          g.strokeStyle = o.colors[tr.part];
          g.lineWidth = th;
          path();
          g.stroke();
        }
        g.restore();
      }
      g.globalAlpha = 1;
      return;
    }
    const seg = (a: number, b: number, y: number, w: number) => {
      const l = X(a) + w / 2,
        r = Math.max(l + 0.01, X(b) - w / 2);
      g.moveTo(l, y);
      g.lineTo(r, y);
    };
    g.beginPath();
    for (const n of ns) seg(n.start_ms, n.end_ms, Y(n.midi), th);
    this.halo(th, u);
    g.lineWidth = th;
    const groups = new Map<string, Note[]>(),
      missed: [Note, number][] = [];
    for (const n of ns) {
      const k = n.start_ms < t ? lost(n) : 0;
      if (k > 0) {
        missed.push([n, k]);
        continue;
      }
      const c = hue(n);
      groups.set(c, [...(groups.get(c) ?? []), n]);
    }
    const idle = (c: string) => (st === 'bars' ? IDLE * 0.78 : c === base ? IDLE : IDLE + 0.1);
    // Notes not sung become dimmer and thinner.
    for (const [n, k] of missed) {
      const c = hue(n);
      g.globalAlpha = idle(c) * (1 - 0.55 * k);
      g.strokeStyle = c;
      g.lineWidth = th * (1 - 0.4 * k);
      g.beginPath();
      seg(n.start_ms, n.end_ms, Y(n.midi), g.lineWidth);
      g.stroke();
    }
    g.lineWidth = th;
    for (const [c, list] of groups) {
      g.globalAlpha = idle(c);
      g.strokeStyle = c;
      g.beginPath();
      for (const n of list) seg(n.start_ms, n.end_ms, Y(n.midi), th);
      g.stroke();
    }
    g.globalAlpha = 1;
  }
  /**
   * The sung part: thicker than the unsung. When on pitch it grows thicker at the playhead, bounces
   * once when done and expands a thin ring outward, then stays filled.
   */
  private sung(
    ns: Note[],
    row: Row,
    X: (t: number) => number,
    Y: (m: number) => number,
    th: number,
    u: number,
    t: number,
  ) {
    const g = this.g,
      o = this.o!,
      st = o.prefs.style,
      solid = st === 'line' || st === 'bars',
      multi = row.tracks.length > 1,
      full = th * (st === 'bars' ? 1 : FULL);
    const bar = (a: number, b: number, y: number, w: number, from = X(a)) => {
      const l = from + w / 2,
        r = Math.max(l + 0.01, X(b) - w / 2);
      g.lineWidth = w;
      g.beginPath();
      g.moveTo(l, y);
      g.lineTo(r, y);
      g.stroke();
    };
    row.tracks.forEach((tr, i) => {
      const color = o.colors[tr.part];
      for (const n of ns) {
        const hits = tr.hits.get(n);
        if (!hits || n.start_ms > t + 200) continue;
        const parts = merge(hits);
        if (!parts.length) continue;
        const both = multi && row.tracks.some((x) => x !== tr && x.hits.has(n)),
          k = both ? 0.55 : 1,
          w = full * k,
          y = Y(n.midi) + (both ? (i ? 1 : -1) * th * 0.4 : 0),
          f: Feel = feel(n, hits, t),
          done = f.share >= 0.8 && t > n.end_ms;
        g.globalAlpha = 1;
        g.strokeStyle = color;
        if (solid) {
          if (done) bar(n.start_ms, n.end_ms, y, w);
          else for (const h of parts) bar(h.a, h.b, y, w);
        }
        if (o.still) continue;
        if (f.on > 0) {
          // The trail gets thicker toward the playhead, and thicker and longer the longer the note
          // is held.
          const h = parts[parts.length - 1],
            grow = w * (0.55 + 0.6 * f.held) * f.on,
            a = Math.max(X(h.a), X(h.b) - (46 + 90 * f.held) * u),
            b = X(h.b),
            mid = (a + b) / 2;
          g.fillStyle = color;
          g.beginPath();
          g.moveTo(a, y - w / 2);
          g.bezierCurveTo(mid, y - w / 2, mid, y - (w + grow) / 2, b, y - (w + grow) / 2);
          g.arc(b, y, (w + grow) / 2, -Math.PI / 2, Math.PI / 2);
          g.bezierCurveTo(mid, y + (w + grow) / 2, mid, y + w / 2, a, y + w / 2);
          g.closePath();
          g.fill();
        }
        if (f.pop >= 0) {
          const out = 1 - (1 - f.pop) ** 3,
            back = (1 - f.pop) ** 2,
            from = done || !solid ? n.start_ms : parts[0].a,
            W = w * (1 + (0.8 + 0.7 * f.held) * f.power * back);
          bar(from, n.end_ms, y, W);
          if (color !== '#ffffff' && color !== '#fff') {
            g.globalAlpha = 0.85 * f.power * back;
            g.strokeStyle = '#fff';
            bar(from, n.end_ms, y, W);
            g.strokeStyle = color;
          }
          if (!this.d.glow) continue;
          const e = (2 + (9 + 6 * f.held) * f.power * out) * u,
            h = w + 2 * e;
          const whole = f.share >= 0.95 && n.end_ms - n.start_ms >= 400;
          if (whole) g.strokeStyle = this.d.judge.perfect;
          g.globalAlpha = f.power * (1 - f.pop) ** 1.2;
          g.lineWidth = Math.max(1, (3 - 2 * out) * u);
          g.beginPath();
          g.roundRect(X(from) - e, y - h / 2, X(n.end_ms) - X(from) + 2 * e, h, h / 2);
          g.stroke();
          if (whole) {
            g.save();
            g.translate(X(n.end_ms), y);
            sparks(g, w * 0.6, w * 0.6, f.pop, u * 0.7, 6, n.start_ms);
            g.restore();
          }
        }
      }
      g.globalAlpha = 1;
    });
  }
  /**
   * Technique symbols: drawn above the note, moving left with it. Drawn below when there is text
   * above, or for the second person in the same row.
   */
  private marks(
    row: Row,
    t: number,
    X: (t: number) => number,
    Y: (m: number) => number,
    y0: number,
    H: number,
    u: number,
  ) {
    const g = this.g,
      o = this.o!,
      k = u * Math.max(0.6, Math.min(1, H / (210 * u))),
      size = 26 * k;
    row.tracks.forEach((tr, i) => {
      const down = o.words || i % 2 > 0;
      let px = -Infinity,
        py = 0;
      for (const m of tr.marks) {
        const n = noteNear(this.p!, (m.a + m.b) / 2, tr.scorePart);
        if (!n || m.b > t || X(m.b) < -size) continue;
        const keep = (v: number) => Math.max(y0 + size / 2, Math.min(y0 + H - size / 2, v)),
          near = () => x - px < size * 1.1 && Math.abs(y - py) < size;
        // Stack outward when overlapping the previous one; with no room outward, place it to its
        // right.
        let x = X((m.a + m.b) / 2),
          y = keep(Y(n.midi) + (down ? 1 : -1) * (size / 2 + 12 * u));
        if (near()) y = keep(py + (down ? 1 : -1) * size * 1.05);
        if (near()) x = px + size * 1.1;
        px = x;
        py = y;
        const age = o.still ? 1 : Math.min(1, (t - m.at) / 180);
        g.globalAlpha = Math.max(0, age);
        drawMark(
          g,
          m.kind,
          o.prefs.technique_style,
          x,
          y,
          k * (1 + 0.5 * (1 - age) ** 2),
          o.colors[tr.part],
        );
      }
    });
    g.globalAlpha = 1;
  }
  private labels(
    ns: Note[],
    t: number,
    X: (t: number) => number,
    Y: (m: number) => number,
    th: number,
    u: number,
    H: number,
  ) {
    const g = this.g,
      o = this.o!,
      f = Math.max(13 * u, Math.min(40 * u, H * 0.11, (X(1000) - X(0)) * (this.em / 1000)));
    g.font = `900 ${f}px ${o.stack}`;
    g.textBaseline = 'alphabetic';
    g.textAlign = 'left';
    g.strokeStyle = 'rgba(0,0,0,.6)';
    g.lineWidth = f * 0.14;
    for (const n of ns) {
      const s = this.words.get(n);
      if (!s) continue;
      const on = t >= n.start_ms,
        now = on && t < n.end_ms,
        x = X(n.start_ms),
        y = Y(n.midi) - th - f * 0.22;
      g.globalAlpha = on && !now ? 0.5 : now ? 1 : 0.88;
      g.strokeText(s, x, y);
      g.fillStyle = now
        ? o.solo
          ? this.rows[0]?.tracks.length > 1 || this.rows.length > 1
            ? o.colors.all
            : o.colors.a
          : o.colors[n.part]
        : '#fff';
      g.fillText(s, x, y);
    }
    g.globalAlpha = 1;
  }
  private line(
    pts: { t: number; m: number }[],
    X: (t: number) => number,
    Y: (m: number) => number,
    color: string,
    width: number,
    alpha: number,
  ) {
    const g = this.g;
    g.globalAlpha = alpha;
    g.strokeStyle = color;
    g.lineWidth = width;
    g.beginPath();
    let q: { t: number; m: number } | null = null;
    for (const a of pts) {
      if (Number.isNaN(a.m)) {
        q = null;
        continue;
      }
      const x = X(a.t);
      if (q && a.t - q.t < 90 && Math.abs(a.m - q.m) < 5) g.lineTo(x, Y(a.m));
      else g.moveTo(x, Y(a.m));
      q = a;
    }
    g.stroke();
    g.globalAlpha = 1;
  }
  /**
   * Color of the singing. A skin changes it only for a single singer; when singing together it must
   * be clear who is who.
   */
  private voiceColor(p: Part) {
    return (this.o!.solo && this.d.trail) || this.o!.colors[p];
  }
  /** The singing just sung. */
  private trail(
    k: Track,
    t: number,
    X: (t: number) => number,
    Y: (m: number) => number,
    y0: number,
    H: number,
    u: number,
    thin: boolean,
  ) {
    const g = this.g,
      o = this.o!,
      tr = k.trail,
      color = this.voiceColor(k.part),
      keep = (y: number) => Math.max(y0 + 7 * u, Math.min(y0 + H - 7 * u, y));
    const tail = o.crowd ? 3200 : TAIL_MS;
    if (o.prefs.show_tail) {
      const w = (thin ? 2.4 : 3.4) * u * this.d.trailWidth;
      let q = null as { t: number; m: number } | null,
        from = tr.length;
      while (from > 0 && tr[from - 1].t > t - tail) from--;
      g.beginPath();
      for (let i = from; i < tr.length; i++) {
        const a = tr[i];
        if (Number.isNaN(a.m)) {
          q = null;
          continue;
        }
        if (q && a.t - q.t < 90 && Math.abs(a.m - q.m) < 5) g.lineTo(X(a.t), keep(Y(a.m)));
        else g.moveTo(X(a.t), keep(Y(a.m)));
        q = a;
      }
      this.halo(w, u * (thin ? 0.5 : 0.8));
      q = null;
      g.strokeStyle = color;
      // The singing fades in four steps, to avoid stroking every small segment separately.
      g.lineWidth = w;
      for (let b = 0; b < 4; b++) {
        g.globalAlpha = 0.34 + b * 0.2;
        g.beginPath();
        const hi = t - tail * (1 - (b + 1) / 4);
        for (; from < tr.length && tr[from].t <= hi + (b === 3 ? 1e9 : 0); from++) {
          const a = tr[from];
          if (Number.isNaN(a.m)) {
            q = null;
            continue;
          }
          if (q && a.t - q.t < 90 && Math.abs(a.m - q.m) < 5) {
            g.moveTo(X(q.t), keep(Y(q.m)));
            g.lineTo(X(a.t), keep(Y(a.m)));
          }
          q = a;
        }
        g.stroke();
      }
      g.globalAlpha = 1;
    }
  }
  /**
   * The position being sung. It grows and glows softly when on pitch. When two people sing the same
   * note they merge into one dot with a color in each half, consistent with the lines behind.
   */
  private dots(
    row: Row,
    t: number,
    dt: number,
    x0: number,
    X: (t: number) => number,
    Y: (m: number) => number,
    y0: number,
    H: number,
    u: number,
  ) {
    const g = this.g,
      o = this.o!,
      multi = row.tracks.length > 1,
      ball = (x: number, y: number, r: number) => {
        g.beginPath();
        g.arc(x, y, r, 0, 7);
        g.fill();
      };
    const all = row.tracks.map((k) => {
      const last = voice(k, t);
      if (!last) return null;
      let on = 0;
      if (!o.still)
        for (const [n, h] of k.hits)
          if (n.start_ms <= t && t < n.end_ms + 70) on = Math.max(on, feel(n, h, t).on);
      const was = this.grip.get(k.part) ?? 0,
        grip = was + (on - was) * (1 - Math.exp(-dt / (on > was ? 45 : 130)));
      this.grip.set(k.part, grip);
      return {
        x: o.prefs.show_tail ? X(last.t) : x0,
        y: Math.max(y0 + 7 * u, Math.min(y0 + H - 7 * u, Y(last.m))),
        r: (multi ? 6.4 : 7) * u * (1 + 0.45 * grip),
        grip,
        color: this.voiceColor(k.part),
      };
    });
    const cut = halves(
      all.map((v) => v && v.y),
      this.up,
      5 * u,
    );
    if (cut) {
      this.up = cut.up;
      all.forEach((v, i) => {
        v!.y = cut.ys[i];
      });
    }
    g.fillStyle = '#000';
    for (const v of all)
      if (v) {
        g.globalAlpha = 0.16;
        ball(v.x, v.y, v.r + 3.4 * u);
        g.globalAlpha = 0.3;
        ball(v.x, v.y, v.r + 1.5 * u);
      }
    all.forEach((v, i) => {
      if (!v) return;
      if (cut) {
        g.save();
        g.beginPath();
        if (i === cut.up) g.rect(0, 0, this.w, cut.mid);
        else g.rect(0, cut.mid, this.w, this.h);
        g.clip();
      }
      g.fillStyle = v.color;
      if (v.grip > 0.02 && this.d.glow)
        for (const [add, a] of [
          [11, 0.05],
          [8, 0.07],
          [5.4, 0.1],
          [3, 0.14],
        ]) {
          g.globalAlpha = a * v.grip;
          ball(v.x, v.y, v.r + add * u);
        }
      g.globalAlpha = 1;
      ball(v.x, v.y, v.r);
      if (cut) g.restore();
    });
    g.globalAlpha = 1;
  }
  /**
   * Judgement: bold text with a soft shadow like the lyrics, without a frame, colored by grade.
   * PERFECT turns gold from left to right with a few sparks; consecutive PERFECTs show a count.
   */
  private judge(x0: number, u: number, now: number) {
    const g = this.g,
      o = this.o!;
    this.flashes = this.flashes.filter((f) => now - f.at < LIFE);
    if (!this.flashes.length) {
      this.shades.clear();
      return;
    }
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    const under = (key: string, rx: number, ry: number, make: () => HTMLCanvasElement) => {
      let c = this.shades.get(key);
      if (!c) this.shades.set(key, (c = make()));
      g.drawImage(c, -rx, -ry, rx * 2, ry * 2);
    };
    const multi = this.rows.length > 1 || this.rows.some((r) => r.tracks.length > 1);
    for (const f of this.flashes) {
      const ms = now - f.at,
        i = this.flashes.indexOf(f),
        j = f.judge,
        best = j === 'perfect',
        z = (j ? SIZE[j] : 15) * u,
        row = this.rows.find((r) => r.tracks.some((t) => t.part === f.part)),
        top = row && this.rows.length > 1 ? row.y * this.h : 0;
      const x =
          x0 +
          (this.flashes.length > 1 && this.rows.length === 1
            ? (i - (this.flashes.length - 1) / 2) * 170 * u
            : 0),
        y = top + 34 * u - (o.still ? 0 : (ms / LIFE) ** 2 * 6 * u),
        alpha = Math.min(1, ms / 60, (LIFE - ms) / 260),
        color = j ? this.d.judge[j] : o.colors[f.part],
        pic = j ? picture(this.d.judges[j]) : null;
      g.font = `900 ${z}px ${o.stack}`;
      const half = g.measureText(f.text).width / 2,
        zoom = o.still || !j ? 1 : pop(ms, best ? 0.28 : 0.14),
        count = f.run > 1 ? `×${f.run}` : '';
      if (pic) {
        // Skin images: the same pop and fade; the streak count and singer line stay as usual.
        const s = within(pic, z * 9, z * 1.9);
        g.save();
        g.translate(x, y);
        if (best && !o.still && this.d.glow && ms < 520)
          sparks(g, s.w / 2, z * 0.4, ms / 520, u * 0.75, 8, f.at, 0.4);
        g.scale(zoom, zoom);
        g.globalAlpha = alpha;
        g.drawImage(pic, -s.w / 2, -s.h / 2, s.w, s.h);
        if (count) {
          const put = (d: CanvasRenderingContext2D) => {
            d.font = `900 ${z * 0.62}px ${o.stack}`;
            d.textAlign = 'left';
            d.textBaseline = 'middle';
            d.fillText(count, s.w / 2 + z * 0.12, z * 0.1);
          };
          under(`${count} ${z} ${s.w}`, s.w / 2 + z * 3, z, () =>
            shade(s.w / 2 + z * 3, z, z, [0.2], put),
          );
          g.fillStyle = color;
          put(g);
        }
        if (multi) {
          g.fillStyle = o.colors[f.part];
          g.beginPath();
          g.roundRect(-s.w * 0.25, s.h / 2 + 2 * u, s.w / 2, 3 * u, 1.5 * u);
          g.fill();
        }
        g.restore();
        g.textAlign = 'center';
        continue;
      }
      g.save();
      g.translate(x, y);
      if (best && !o.still && this.d.glow && ms < 520)
        sparks(g, half, z * 0.3, ms / 520, u * 0.75, 8, f.at, 0.4);
      const write = (d: CanvasRenderingContext2D) => {
        d.textAlign = 'center';
        d.textBaseline = 'middle';
        d.font = `900 ${z}px ${o.stack}`;
        d.fillText(f.text, 0, 0);
        if (count) {
          d.textAlign = 'left';
          d.font = `900 ${z * 0.62}px ${o.stack}`;
          d.fillText(count, half + z * 0.22, z * 0.1);
        }
        if (multi && j) {
          d.beginPath();
          d.roundRect(-half * 0.5, z * 0.58, half, 3 * u, 1.5 * u);
          d.fill();
        }
      };
      g.scale(zoom, zoom);
      g.globalAlpha = alpha;
      const rx = half + z * (count ? 3 : 0.8);
      under(`${f.text} ${count} ${z} ${multi && !!j}`, rx, z * 1.4, () =>
        shade(rx, z * 1.4, z, [0.34, 0.1], write),
      );
      g.fillStyle = color;
      write(g);
      const wipe = best && !o.still ? Math.min(1, Math.max(0, (ms - 60) / 260)) : 1;
      if (wipe < 1) {
        g.save();
        g.beginPath();
        g.rect(-half + wipe * 2 * half, -z, 3 * half, 2 * z);
        g.clip();
        g.fillStyle = '#fff';
        write(g);
        g.restore();
      }
      // With several people, the singer's color is underneath, to show whose it is.
      if (multi && j) {
        g.fillStyle = o.colors[f.part];
        g.beginPath();
        g.roundRect(-half * 0.5, z * 0.58, half, 3 * u, 1.5 * u);
        g.fill();
      }
      g.restore();
    }
    g.globalAlpha = 1;
  }
}
/** The position being sung: the singing within the last 160 ms. */
function voice(k: Track, t: number): { t: number; m: number } | null {
  const tr = k.trail;
  for (let i = tr.length - 1; i >= 0 && i > tr.length - 6; i--)
    if (!Number.isNaN(tr[i].m) && t - tr[i].t < 160 && t - tr[i].t > -400) return tr[i];
  return null;
}
/** Pop: shrink back from enlarged, overshoot slightly and stop. */
function pop(ms: number, big: number): number {
  if (ms < 95) {
    const k = 1 - ms / 95;
    return 0.96 + (0.04 + big) * k * k;
  }
  return ms < 190 ? 0.96 + 0.04 * ((ms - 95) / 95) : 1;
}
/**
 * Gold sparks flying out from the edge of an ellipse. k is the progress 0–1; the same seed gives
 * the same result every time.
 */
function sparks(
  g: CanvasRenderingContext2D,
  rx: number,
  ry: number,
  k: number,
  u: number,
  count: number,
  seed: number,
  flat = 1,
) {
  const out = 1 - (1 - k) ** 3;
  g.lineCap = 'round';
  for (let i = 0; i < count; i++) {
    const r = Math.sin(seed * 0.013 + i * 127.1) * 43758.545,
      v = r - Math.floor(r),
      a = ((i + 0.25 + v * 0.5) / count) * Math.PI * 2,
      c = Math.cos(a),
      s = Math.sin(a),
      far = (16 + 34 * v) * u * out,
      len = (4 + 9 * v) * u * (1 - k),
      x = c * (rx + far),
      y = s * (ry + far * flat) + 10 * u * k * k * flat;
    g.globalAlpha = (1 - k) ** 0.8;
    g.strokeStyle = i % 3 ? '#ffd24a' : '#fff6c9';
    g.lineWidth = (1.6 + 1.6 * v) * u;
    g.beginPath();
    g.moveTo(x, y);
    g.lineTo(x + c * len, y + s * len * flat);
    g.stroke();
  }
}
function merge(h: Hit[]): Hit[] {
  const o: Hit[] = [];
  for (const x of h) {
    if (x.c <= 0.35) continue;
    const l = o[o.length - 1];
    if (l && x.a - l.b < 50) l.b = x.b;
    else o.push({ ...x });
  }
  return o;
}
