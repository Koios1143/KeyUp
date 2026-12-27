import type { F0Track, Part, Section } from '@/lib/api/types';
import { noteName } from '@/lib/ui/format';
import { laneOf, lineText, SURE, type Doc, type ELine, type ENote, type EToken } from './model';
import { columns, type Peaks } from './peaks';
import { firstVisible, longest, midiOf, msOf, stamp, xOf, yOf, type View } from './time';

/** Timeline layout, drawing and hit testing. Only the visible range is processed. */
export const GUT = 56,
  BAR = 12;
export type Lane = { key: string; part: Part; background: boolean; y: number; h: number };
export type Layout = {
  ruler: number;
  wave: { y: number; h: number };
  lanes: Lane[];
  roll: { y: number; h: number };
  w: number;
  h: number;
};
const ORDER: Part[] = ['a', 'b', 'c', 'd', 'all'];
/**
 * With `roll` false, pitch is not drawn (simple mode songs) and the waveform uses the extra height.
 */
export function layout(doc: Doc, w: number, h: number, roll = true): Layout {
  const keys = new Map<string, { part: Part; background: boolean }>();
  for (const l of doc.lines) keys.set(laneOf(l), l);
  if (!keys.size) keys.set('a', { part: 'a', background: false });
  const list = [...keys].sort(
    ([, a], [, b]) =>
      ORDER.indexOf(a.part) - ORDER.indexOf(b.part) || Number(a.background) - Number(b.background),
  );
  const ruler = 28,
    lh = !roll ? 56 : list.length > 3 ? 38 : list.length > 2 ? 44 : 50,
    wh = roll
      ? h < 480
        ? 46
        : 68
      : Math.max(60, Math.min(260, h - ruler - 24 - list.length * (lh + 2)));
  let y = ruler + wh + 4;
  const lanes = list.map(([key, l]) => {
    const r = { key, part: l.part, background: l.background, y, h: lh };
    y += lh + 2;
    return r;
  });
  y += 4;
  return {
    ruler,
    wave: { y: ruler, h: wh },
    lanes,
    roll: roll ? { y, h: Math.max(60, h - y) } : { y: h, h: 0 },
    w,
    h,
  };
}
export type Palette = {
  ink: string;
  parts: Record<Part, string>;
  warn: string;
  head: string;
  font: string;
  bg: string;
};
export function palette(el: Element): Palette {
  const s = getComputedStyle(el),
    v = (k: string) => s.getPropertyValue(k).trim();
  return {
    ink: '#fff',
    parts: {
      a: v('--a'),
      b: v('--b'),
      c: v('--c'),
      d: v('--d'),
      e: v('--a'),
      f: v('--b'),
      g: v('--c'),
      h: v('--d'),
      all: v('--all'),
    },
    warn: v('--warn'),
    head: v('--bad'),
    font: s.fontFamily,
    bg: v('--bg'),
  };
}
export type Scene = {
  view: View;
  lay: Layout;
  doc: Doc;
  line: string | null;
  toks: ReadonlySet<number>;
  notes: ReadonlySet<number>;
  range: { a: number; b: number } | null;
  peaks: Peaks | null;
  f0: F0Track | null;
  div: number;
  sections: Section[];
  conflicts: ReadonlySet<string>;
  pal: Palette;
  labels: { section: (s: Section) => string; lane: (l: Lane) => string };
};

const round = (
  c: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
) => {
  c.beginPath();
  c.roundRect(x, y, Math.max(1, w), h, Math.max(0, Math.min(r, w / 2, h / 2)));
};
/**
 * Narrow text slightly if it does not quite fit; cut long text off at the right, and skip one or
 * two characters that do not fit, to avoid showing half a character.
 */
function label(
  c: CanvasRenderingContext2D,
  s: string,
  x: number,
  y: number,
  w: number,
  center = false,
) {
  if (w < 9) return;
  const m = c.measureText(s).width;
  if (m <= w) {
    c.fillText(s, center ? x + (w - m) / 2 : x, y);
    return;
  }
  if (w >= m * 0.62) {
    c.save();
    c.translate(x, y);
    c.scale(w / m, 1);
    c.fillText(s, 0, 0);
    c.restore();
    return;
  }
  if (s.length < 3) return;
  c.save();
  c.beginPath();
  c.rect(x, y - 20, w, 40);
  c.clip();
  c.fillText(s, x, y);
  c.restore();
}
export function draw(c: CanvasRenderingContext2D, s: Scene) {
  const { view: v, lay: L, doc, pal } = s,
    W = L.w - GUT,
    o = doc.offset_ms,
    t0 = v.t0,
    t1 = msOf(v, W),
    X = (ms: number) => GUT + xOf(v, ms);
  c.clearRect(0, 0, L.w, L.h);
  c.textBaseline = 'middle';
  // Selected time range
  if (s.range) {
    c.fillStyle = 'rgb(255 255 255 / .09)';
    const a = X(s.range.a);
    c.fillRect(a, 0, X(s.range.b) - a, L.h);
  }
  c.save();
  c.beginPath();
  c.rect(GUT, 0, W, L.h);
  c.clip();
  // Piano roll
  const R = L.roll;
  c.save();
  c.beginPath();
  c.rect(GUT, R.y, W, R.h);
  c.clip();
  const top = Math.ceil(v.m1),
    bottom = Math.floor(midiOf(v, R.h));
  for (let m = bottom; m <= top; m++) {
    const k = ((m % 12) + 12) % 12,
      y = R.y + yOf(v, m + 0.5);
    if ([1, 3, 6, 8, 10].includes(k)) {
      c.fillStyle = 'rgb(255 255 255 / .035)';
      c.fillRect(GUT, y, W, v.row);
    }
    if (k === 0) {
      c.fillStyle = 'rgb(255 255 255 / .16)';
      c.fillRect(GUT, Math.round(y + v.row), W, 1);
    }
  }
  c.restore();
  // Beat lines
  const B = doc.beats_ms;
  if (B.length > 1) {
    let i = 0,
      hi = B.length;
    while (i < hi) {
      const m = (i + hi) >> 1;
      if (B[m] < t0) i = m + 1;
      else hi = m;
    }
    i = Math.max(0, i - 1);
    const px = (B[Math.min(B.length - 1, i + 1)] - B[i]) * v.scale,
      every = px < 7 ? Math.ceil(7 / Math.max(px, 0.2) / 4) * 4 : 1,
      sub = px / s.div >= 9 ? s.div : 1;
    for (i -= i % every; i < B.length && B[i] <= t1; i += every) {
      const x = Math.round(X(B[i]));
      c.fillStyle = 'rgb(255 255 255 / .13)';
      c.fillRect(x, L.ruler, 1, L.h);
      if (sub > 1 && B[i + 1]) {
        c.fillStyle = 'rgb(255 255 255 / .06)';
        for (let k = 1; k < sub; k++)
          c.fillRect(Math.round(X(B[i] + ((B[i + 1] - B[i]) * k) / sub)), L.ruler, 1, L.h);
      }
    }
  }
  ruler(c, s, X, t0, t1);
  if (s.peaks) wave(c, s, W);
  c.font = `700 15px ${pal.font}`;
  const now = firstVisible(doc.lines, t0 - o, longest(doc.lines));
  for (let i = now; i < doc.lines.length && doc.lines[i].start_ms + o <= t1; i++) {
    const l = doc.lines[i];
    if (l.end_ms + o < t0) continue;
    const lane = L.lanes.find((x) => x.key === laneOf(l));
    if (lane) line(c, s, l, lane, X, o, W);
  }
  // Notes and the original singer's pitch
  c.beginPath();
  c.rect(GUT, R.y, W, R.h);
  c.clip();
  const words = names(doc);
  for (
    let i = firstVisible(doc.notes, t0 - o, longest(doc.notes));
    i < doc.notes.length && doc.notes[i].start_ms + o <= t1;
    i++
  )
    note(c, s, doc.notes[i], X, o);
  // When viewing the whole song the curve would turn into a solid mass and hide the notes.
  if (s.f0 && v.scale > 0.008) curve(c, s, s.f0, X, t0, t1);
  if (v.row >= 14)
    for (
      let i = firstVisible(doc.notes, t0 - o, longest(doc.notes));
      i < doc.notes.length && doc.notes[i].start_ms + o <= t1;
      i++
    )
      lyric(c, s, doc.notes[i], X, o, words);
  c.restore();
  gutter(c, s);
}
const nameCache = new WeakMap<object, Map<number, string>>();
const names = (doc: Doc) => {
  let m = nameCache.get(doc.lines);
  if (!m) {
    m = new Map(doc.lines.flatMap((l) => l.tokens.map((t) => [t.id, t.text.trim()] as const)));
    nameCache.set(doc.lines, m);
  }
  return m;
};
function ruler(
  c: CanvasRenderingContext2D,
  s: Scene,
  X: (n: number) => number,
  t0: number,
  t1: number,
) {
  const { pal, view: v } = s;
  c.font = `500 13px ${pal.font}`;
  const step =
    [100, 250, 500, 1000, 2000, 5000, 10000, 15000, 30000, 60000].find((x) => x * v.scale > 84) ??
    60000;
  for (let t = Math.max(0, Math.ceil(t0 / step) * step); t <= t1; t += step) {
    const x = Math.round(X(t));
    c.fillStyle = 'rgb(255 255 255 / .3)';
    c.fillRect(x, 20, 1, 8);
    c.fillStyle = 'rgb(255 255 255 / .6)';
    c.fillText(step < 1000 ? stamp(t) : stamp(t).replace(/\.\d+$/, ''), x + 5, 11);
  }
  c.fillStyle = 'rgb(255 255 255 / .12)';
  c.fillRect(GUT, s.lay.ruler - 1, s.lay.w, 1);
  for (const q of s.sections) {
    if (q.end_ms < t0 || q.start_ms > t1) continue;
    const a = X(q.start_ms);
    c.fillStyle = q.kind === 'chorus' ? 'rgb(255 255 255 / .75)' : 'rgb(255 255 255 / .35)';
    c.fillRect(a + 1, s.lay.ruler - 3, X(q.end_ms) - a - 2, 3);
  }
}
let buf = new Float32Array(0);
function wave(c: CanvasRenderingContext2D, s: Scene, W: number) {
  const { y, h } = s.lay.wave,
    m = y + h / 2,
    w = Math.ceil(W);
  if (buf.length < w * 2) buf = new Float32Array(w * 2);
  columns(s.peaks!, s.view.t0, 1 / s.view.scale, w, buf);
  c.fillStyle = 'rgb(255 255 255 / .5)';
  c.beginPath();
  for (let x = 0; x < w; x++) {
    const a = buf[x * 2 + 1] * (h / 2 - 3),
      b = -buf[x * 2] * (h / 2 - 3);
    c.rect(GUT + x, m - a, 1, Math.max(1, a + b));
  }
  c.fill();
}
function line(
  c: CanvasRenderingContext2D,
  s: Scene,
  l: ELine,
  lane: Lane,
  X: (n: number) => number,
  o: number,
  W: number,
) {
  const { pal } = s,
    on = l.id === s.line,
    a = X(l.start_ms + o),
    b = X(l.end_ms + o),
    col = pal.parts[l.part],
    y = lane.y + BAR,
    h = lane.h - BAR;
  c.globalAlpha = on ? 1 : 0.5;
  c.fillStyle = col;
  round(c, a, lane.y + 4, b - a, on ? 5 : 3, 3);
  c.fill();
  c.globalAlpha = 1;
  if (s.conflicts.has(l.id)) {
    c.fillStyle = pal.warn;
    c.beginPath();
    c.arc(Math.max(a, GUT) + 5, lane.y + 5, 5, 0, 7);
    c.fill();
  }
  if (l.tokens.length && (b - a) / l.tokens.length < 13) {
    c.globalAlpha = 0.16;
    c.fillStyle = col;
    round(c, a, y + 1, b - a - 1, h - 2, 5);
    c.fill();
    c.globalAlpha = 1;
    c.fillStyle = 'rgb(255 255 255 / .85)';
    label(c, lineText(l), Math.max(a, GUT) + 5, y + h / 2, b - Math.max(a, GUT) - 9);
    return;
  }
  for (const t of l.tokens) token(c, s, t, X(t.start_ms + o), X(t.end_ms + o), y, h, col, on, W);
}
function token(
  c: CanvasRenderingContext2D,
  s: Scene,
  t: EToken,
  a: number,
  b: number,
  y: number,
  h: number,
  col: string,
  on: boolean,
  W: number,
) {
  if (b < GUT || a > GUT + W) return;
  const sel = s.toks.has(t.id),
    w = b - a;
  c.fillStyle = col;
  c.globalAlpha = sel ? 1 : on ? 0.26 : 0.14;
  round(c, a + 0.5, y + 1, w - 1, h - 2, 5);
  c.fill();
  c.globalAlpha = 1;
  if (t.confidence < SURE && !sel) {
    c.fillStyle = s.pal.warn;
    for (let x = a + 4; x < b - 5; x += 7) c.fillRect(x, y + h - 5, 4, 2);
  }
  c.fillStyle = sel ? '#0b0b0d' : '#fff';
  label(c, t.text.trim(), a + 4, y + h / 2, w - 8, true);
}
function note(
  c: CanvasRenderingContext2D,
  s: Scene,
  n: ENote,
  X: (n: number) => number,
  o: number,
) {
  const { view: v, lay: L, pal } = s,
    a = X(n.start_ms + o),
    w = X(n.end_ms + o) - a,
    h = Math.max(6, v.row - 1),
    y = L.roll.y + yOf(v, n.midi) - h / 2;
  if (y > L.h || y + h < L.roll.y) return;
  const sel = s.notes.has(n.id),
    col = pal.parts[n.part];
  round(c, a, y, w - 1, h, 4);
  c.fillStyle = col;
  c.globalAlpha = sel
    ? 1
    : n.tok === null || (n.line !== null && s.doc.lines.find((l) => l.id === n.line)?.spoken)
      ? 0.12
      : n.confidence < 0.6
        ? 0.28
        : 0.5;
  c.fill();
  c.globalAlpha = 1;
  if (!sel) {
    c.strokeStyle = col;
    c.globalAlpha = n.confidence < 0.6 ? 0.9 : 0.75;
    c.lineWidth = 1;
    if (n.confidence < 0.6) c.setLineDash([3, 3]);
    c.stroke();
    c.setLineDash([]);
    c.globalAlpha = 1;
  }
}
/** Text on a note is drawn above the pitch line, with a dark outline to keep it legible. */
function lyric(
  c: CanvasRenderingContext2D,
  s: Scene,
  n: ENote,
  X: (n: number) => number,
  o: number,
  words: Map<number, string>,
) {
  const word = n.tok === null ? '' : words.get(n.tok),
    a = X(n.start_ms + o),
    w = X(n.end_ms + o) - a;
  if (!word || w < 16) return;
  const h = s.view.row - 1,
    y = s.lay.roll.y + yOf(s.view, n.midi) + 0.5,
    size = Math.min(15, h);
  if (y < s.lay.roll.y - h || y > s.lay.h + h) return;
  c.font = `700 ${size}px ${s.pal.font}`;
  const sel = s.notes.has(n.id),
    x = Math.max(a, GUT) + 4;
  if (c.measureText(word).width > a + w - x) return;
  if (!sel) {
    c.strokeStyle = 'rgb(6 6 7 / .8)';
    c.lineWidth = 3;
    c.lineJoin = 'round';
    c.strokeText(word, x, y);
  }
  c.fillStyle = sel ? '#0b0b0d' : '#fff';
  c.fillText(word, x, y);
}
function curve(
  c: CanvasRenderingContext2D,
  s: Scene,
  f: F0Track,
  X: (n: number) => number,
  t0: number,
  t1: number,
) {
  const step = Math.max(1, Math.floor(1 / (f.hop_ms * s.view.scale))),
    y0 = s.lay.roll.y;
  let up = true,
    prev = 0;
  c.beginPath();
  for (
    let i = Math.max(0, Math.floor(t0 / f.hop_ms / step) * step);
    i < f.cents.length && i * f.hop_ms <= t1;
    i += step
  ) {
    const v = f.cents[i];
    if (!v) {
      up = true;
      continue;
    }
    const x = X((i + 0.5) * f.hop_ms),
      y = y0 + yOf(s.view, v / 100);
    if (up || Math.abs(v - prev) > 700) c.moveTo(x, y);
    else c.lineTo(x, y);
    up = false;
    prev = v;
  }
  c.strokeStyle = s.pal.warn;
  c.lineWidth = 1.75;
  c.lineJoin = 'round';
  c.stroke();
}
function gutter(c: CanvasRenderingContext2D, s: Scene) {
  const { lay: L, view: v, pal } = s;
  c.fillStyle = pal.bg;
  c.fillRect(0, 0, GUT - 1, L.h);
  c.fillStyle = 'rgb(255 255 255 / .12)';
  c.fillRect(GUT - 1, 0, 1, L.h);
  c.font = `700 14px ${pal.font}`;
  for (const l of L.lanes) {
    c.fillStyle = pal.parts[l.part];
    c.globalAlpha = l.background ? 0.7 : 1;
    label(c, s.labels.lane(l), 10, l.y + BAR + (l.h - BAR) / 2, GUT - 12);
    c.globalAlpha = 1;
  }
  c.save();
  c.beginPath();
  c.rect(0, L.roll.y, GUT, L.roll.h);
  c.clip();
  c.font = `500 13px ${pal.font}`;
  const every = v.row >= 17 ? 1 : v.row >= 9 ? 2 : 12;
  for (let m = Math.floor(midiOf(v, L.roll.h)); m <= v.m1; m++) {
    const k = ((m % 12) + 12) % 12;
    if (
      every === 12
        ? k
        : every === 2
          ? ![0, 2, 4, 5, 7, 9, 11].includes(k) || (v.row < 13 && ![0, 4, 7].includes(k))
          : false
    )
      continue;
    c.fillStyle = k === 0 ? '#fff' : 'rgb(255 255 255 / .56)';
    const n = noteName(m),
      w = c.measureText(n).width;
    c.fillText(n, GUT - 9 - w, L.roll.y + yOf(v, m));
  }
  c.restore();
}

export type Hit =
  | { kind: 'ruler' | 'wave' | 'roll' | 'gutter' }
  | { kind: 'lane'; lane: Lane }
  | { kind: 'line'; line: ELine }
  | { kind: 'token'; line: ELine; token: EToken; edge: 'start' | 'end' | null }
  | { kind: 'note'; note: ENote; edge: 'start' | 'end' | null };
/**
 * The grabbable range of an edge; in items that are too narrow, the middle is still left for
 * moving.
 */
const edge = (x: number, a: number, b: number, grip: number) => {
  const g = Math.min(grip, (b - a) / 3.2);
  return x < a + g ? 'start' : x > b - g ? 'end' : null;
};
export function hit(
  s: Pick<Scene, 'view' | 'lay' | 'doc' | 'notes'>,
  x: number,
  y: number,
  grip = 7,
): Hit {
  const { lay: L, view: v, doc } = s;
  if (y < L.ruler) return { kind: 'ruler' };
  if (x < GUT) return { kind: 'gutter' };
  if (y < L.wave.y + L.wave.h) return { kind: 'wave' };
  const o = doc.offset_ms,
    ms = msOf(v, x - GUT) - o,
    px = (t: number) => GUT + xOf(v, t + o);
  const lane = L.lanes.find((l) => y >= l.y && y < l.y + l.h + 2);
  if (lane) {
    const pad = grip / v.scale;
    let best: Hit | null = null;
    for (
      let i = firstVisible(doc.lines, ms - pad, longest(doc.lines));
      i < doc.lines.length && doc.lines[i].start_ms <= ms + pad;
      i++
    ) {
      const l = doc.lines[i];
      if (laneOf(l) !== lane.key || l.end_ms < ms - pad) continue;
      const inside = l.start_ms <= ms && ms < l.end_ms;
      if (
        y < lane.y + BAR ||
        (l.tokens.length && ((l.end_ms - l.start_ms) * v.scale) / l.tokens.length < 13)
      ) {
        if (inside) return { kind: 'line', line: l };
        continue;
      }
      const t = l.tokens.find((k) => k.start_ms <= ms && ms < k.end_ms);
      if (t)
        return {
          kind: 'token',
          line: l,
          token: t,
          edge: edge(x, px(t.start_ms), px(t.end_ms), grip),
        };
      const near = l.tokens.find(
        (k) => Math.min(Math.abs(k.start_ms - ms), Math.abs(k.end_ms - ms)) < pad * 0.6,
      );
      if (near)
        best ??= {
          kind: 'token',
          line: l,
          token: near,
          edge: Math.abs(near.start_ms - ms) < Math.abs(near.end_ms - ms) ? 'start' : 'end',
        };
      else if (inside) best ??= { kind: 'line', line: l };
    }
    return best ?? { kind: 'lane', lane };
  }
  if (y >= L.roll.y) {
    const m = midiOf(v, y - L.roll.y),
      slack = Math.max(0.5, 5 / v.row),
      list: ENote[] = [];
    for (
      let i = firstVisible(doc.notes, ms, longest(doc.notes));
      i < doc.notes.length && doc.notes[i].start_ms <= ms;
      i++
    )
      if (doc.notes[i].end_ms > ms && Math.abs(doc.notes[i].midi - m) <= slack)
        list.push(doc.notes[i]);
    list.sort(
      (a, b) =>
        Number(s.notes.has(b.id)) - Number(s.notes.has(a.id)) ||
        Math.abs(a.midi - m) - Math.abs(b.midi - m),
    );
    const n = list[0];
    if (n) return { kind: 'note', note: n, edge: edge(x, px(n.start_ms), px(n.end_ms), grip) };
  }
  return { kind: 'roll' };
}
