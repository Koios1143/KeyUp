import type { Lang, Line, LyricPrefs, Part } from '@/lib/api/types';
import { PLAIN, type Draw } from '@/lib/skin/overlay';
import { countdown, karaokeSlots } from '../chart/lyrics';
import { lineAt, type PLine, type Prepared } from '../chart/prepare';
import { fontStack, lineLang, LineArt, type Style } from './text';

type Block = { line: PLine; art: LineArt; under: LineArt[]; w: number; h: number };
export type LyricsOptions = {
  prefs: LyricPrefs;
  colors: Record<Part, string>;
  /** With only one singer all lines share one color */
  solo: boolean;
  lang: Lang;
  /** `UiPrefs.theme.font` */
  font?: string;
  /** The skin's lyric colors */
  draw?: Draw;
  /** Portrait screen: size text by height, center it and allow one more wrapped row */
  portrait: boolean;
};

/** The lyrics canvas. Two lines (karaoke, on_pitch) or scrolling (scroll). */
export class LyricsView {
  private g: CanvasRenderingContext2D;
  private w = 0;
  private h = 0;
  private dpr = 1;
  private p: Prepared | null = null;
  private o: LyricsOptions | null = null;
  private blocks: Block[] = [];
  private slotH: number[][] = [];
  private size = 0;
  private tops: number[] = [];
  private scroll = NaN;
  private dirty = true;
  private boxes: { index: number; y0: number; y1: number }[] = [];
  private blank = false;
  private last = '';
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
    this.dirty = true;
  }
  set(p: Prepared | null, o: LyricsOptions) {
    this.p = p;
    this.o = o;
    this.dirty = true;
    this.scroll = NaN;
  }
  private clear() {
    for (const b of this.blocks) {
      b.art.free();
      for (const u of b.under) u.free();
    }
    this.blocks = [];
  }
  private build() {
    this.dirty = false;
    this.last = '-';
    this.clear();
    const { p, o, w, h } = this;
    if (!p || !o || !w || !h) return;
    const wide = !o.portrait,
      scroll = o.prefs.layout === 'scroll',
      shrink = o.prefs.layout === 'on_pitch' ? (wide ? 0.62 : 0.78) : scroll ? 0.82 : 1;
    // Landscape is sized by width; in portrait the text would be too small to read, so size by
    // height and allow wrapping.
    let size =
      Math.max(22 * this.dpr, Math.min(w * (wide ? 0.0535 : 0.094), h * (wide ? 0.24 : 0.2))) *
      o.prefs.scale *
      shrink;
    const inset = scroll ? 0.96 : 1,
      d = o.draw ?? PLAIN;
    const make = (l: Line, k: number, align: Style['align']): LineArt =>
      new LineArt(l, {
        size: size * k,
        max: w * inset - size * 0.2,
        stack: fontStack(lineLang(l, o.lang), o.font),
        lang: o.lang,
        ruby: o.prefs.ruby,
        chinese: o.prefs.chinese_reading,
        roman: o.prefs.roman,
        translation: o.prefs.translation ?? null,
        idle: o.prefs.idle_opacity,
        outline: o.prefs.outline,
        color: (o.solo && d.sung) || o.colors[o.solo ? 'a' : l.part],
        unsung: d.unsung,
        edge: d.outline,
        shadow: d.shadow,
        minRows: wide ? 2 : 3,
        align,
      });
    for (let tries = 0; ; tries++) {
      this.blocks = p.lines.map((line) => {
        const align = scroll ? 'left' : !wide ? 'center' : line.slot % 2 ? 'right' : 'left',
          art = make(line, line.background ? 0.62 : 1, align),
          under = line.under.map((u) => make(u, 0.5, align));
        return {
          line,
          art,
          under,
          w: Math.max(art.width, ...under.map((u) => u.width)),
          h: art.height + under.reduce((a, u) => a + u.height, 0),
        };
      });
      this.slotH = p.paragraphs.map((q) => {
        const m: number[] = [];
        for (let i = q.first; i <= q.last; i++) {
          const b = this.blocks[i];
          m[b.line.slot] = Math.max(m[b.line.slot] ?? 0, b.h);
        }
        return Array.from(m, (x) => x ?? 0);
      });
      const tall = scroll
        ? 0
        : Math.max(
            0,
            ...this.slotH.map((m) => m.reduce((a, b) => a + b, 0) + (m.length - 1) * size * 0.2),
          );
      if (tall <= h || tries > 9 || size < 14 * this.dpr) break;
      size *= Math.max(0.8, Math.min(0.95, Math.sqrt(h / tall)));
    }
    this.size = size;
    let y = 0;
    this.tops = this.blocks.map((b, i) => {
      const top = y;
      y +=
        b.h +
        size *
          (this.blocks[i + 1] && this.blocks[i + 1].line.paragraph !== b.line.paragraph
            ? 1.3
            : 0.42);
      return top;
    });
  }
  /** Pre-render at most one line per frame, to avoid drawing too much at once on a line change. */
  private warm(from: number) {
    for (let i = Math.max(0, from); i < Math.min(this.blocks.length, from + 5); i++) {
      const b = this.blocks[i],
        todo = [b.art, ...b.under].find((a) => !a.painted);
      if (todo) {
        todo.paint();
        return;
      }
    }
    for (const [i, b] of this.blocks.entries())
      if (b.art.painted && (i < from - 6 || i > from + 14)) {
        b.art.free();
        b.under.forEach((u) => u.free());
        return;
      }
  }
  private put(b: Block, x: number, y: number, t: number, alpha: number, zoom = 1) {
    for (const a of [b.art, ...b.under]) if (!a.painted) a.paint();
    b.art.draw(this.g, x, y, t, alpha, zoom);
    let v = y + b.art.height * zoom;
    for (const u of b.under) {
      u.draw(
        this.g,
        b.art.style.align === 'right'
          ? x + (b.art.width - u.width) * zoom
          : b.art.style.align === 'center'
            ? x + ((b.art.width - u.width) / 2) * zoom
            : x,
        v,
        t,
        alpha,
        zoom,
      );
      v += u.height * zoom;
    }
  }
  private dots(x: number, y: number, n: number, alpha: number, color: string) {
    const g = this.g,
      r = this.size * 0.085;
    g.fillStyle = color;
    for (let i = 0; i < 3; i++) {
      g.globalAlpha = alpha * (i < n ? 0.95 : 0.22);
      g.beginPath();
      g.arc(x + r + i * r * 3.6, y, r, 0, 7);
      g.fill();
    }
    g.globalAlpha = 1;
  }
  draw(t: number, dt: number, rate: number, reduced = false) {
    if (this.dirty) this.build();
    const { g, p, o, w, h } = this;
    if (!p || !o || !this.blocks.length) {
      if (!this.blank) {
        g.clearRect(0, 0, w, h);
        this.blank = true;
      }
      return;
    }
    const cur = lineAt(p, t, 300);
    if (o.prefs.layout === 'scroll') {
      g.clearRect(0, 0, w, h);
      this.blank = false;
      this.drawScroll(t, dt, rate, reduced);
      this.warm(cur < 0 ? this.blocks.length : cur);
      return;
    }
    const shown = karaokeSlots(p, t),
      dotsOf = (l: PLine) => {
        const q = p.paragraphs[l.paragraph];
        return l.index === q.first
          ? countdown(
              q.start,
              t,
              l.paragraph ? q.start - p.paragraphs[l.paragraph - 1].end : Infinity,
              rate,
            )
          : null;
      };
    // Do not redraw when no pixel would change (long notes, between lines, paused), which saves
    // uploading and compositing the whole canvas.
    const stamp = shown
      .map((s) => {
        const b = this.blocks[s.line.index],
          c = dotsOf(s.line);
        return `${s.line.index}:${Math.round(s.alpha * 100)}:${[b.art, ...b.under].map((a) => a.stamp(t)).join('/')}:${c?.dots ? `${c.dots},${Math.round(c.alpha * 50)}` : ''}`;
      })
      .join('|');
    if (stamp === this.last) {
      this.warm(cur < 0 ? this.blocks.length : cur);
      return;
    }
    this.last = stamp;
    if (shown.length || !this.blank) g.clearRect(0, 0, w, h);
    this.blank = !shown.length;
    for (const s of shown) {
      const b = this.blocks[s.line.index],
        hs = this.slotH[s.line.paragraph],
        gap = this.size * 0.2;
      let y = h;
      for (let i = hs.length - 1; i >= s.slot; i--) y -= hs[i] + (i < hs.length - 1 ? gap : 0);
      y += hs[s.slot] - b.h;
      const m = this.size * 0.1,
        x =
          b.art.style.align === 'right'
            ? w - m - b.art.width
            : b.art.style.align === 'center'
              ? (w - b.art.width) / 2
              : m;
      this.put(b, x, y, t, s.alpha);
      const c = dotsOf(s.line);
      if (c?.dots)
        this.dots(x + b.art.left, y - this.size * 0.14, c.dots, c.alpha, b.art.style.color);
    }
    this.warm(cur < 0 ? this.blocks.length : cur);
  }
  private drawScroll(t: number, dt: number, rate: number, reduced: boolean) {
    const p = this.p!,
      { h, size } = this,
      active: number[] = [];
    for (const l of p.lines) if (t >= l.start_ms - 120 && t < l.end_ms + 160) active.push(l.index);
    // Scroll into place before the line starts, so the next line is already in view during the
    // breath.
    let focus = 0;
    for (const l of p.lines)
      if (t >= Math.min(l.start_ms - 120, (p.lines[l.index - 1]?.end_ms ?? 0) + 350))
        focus = l.index;
    if (active.length) focus = Math.min(focus, active[0] === focus ? focus : Math.max(...active));
    const target = this.tops[focus] - h * 0.32;
    if (!Number.isFinite(this.scroll) || Math.abs(target - this.scroll) > h * 1.6 || reduced)
      this.scroll = target;
    else this.scroll += (target - this.scroll) * (1 - Math.exp(-dt / 150));
    this.boxes = [];
    for (let i = 0; i < this.blocks.length; i++) {
      const b = this.blocks[i],
        y = this.tops[i] - this.scroll;
      if (y > h || y + b.h < 0) continue;
      const on = active.includes(i),
        d = Math.abs(i - focus),
        edge = Math.min(1, Math.max(0, (h - y) / (h * 0.22)), Math.max(0, (y + b.h) / (h * 0.16))),
        alpha = (on ? 1 : i < focus ? 0.42 : Math.max(0.34, 0.86 - d * 0.14)) * edge;
      this.put(b, size * 0.1, y, on || i === focus ? t : i < focus ? -1 : t, alpha);
      this.boxes.push({ index: i, y0: y / this.dpr, y1: (y + b.h) / this.dpr });
      const q = p.paragraphs[b.line.paragraph];
      if (i === q.first) {
        const c = countdown(
          q.start,
          t,
          b.line.paragraph ? q.start - p.paragraphs[b.line.paragraph - 1].end : Infinity,
          rate,
        );
        if (c.dots) this.dots(size * 0.1, y - size * 0.22, c.dots, c.alpha, b.art.style.color);
      }
    }
  }
  /** Which line y (CSS pixels) falls on in the scrolling layout. */
  hit(y: number): PLine | null {
    const b = this.boxes.find((x) => y >= x.y0 && y < x.y1);
    return b ? (this.p?.lines[b.index] ?? null) : null;
  }
  /**
   * The height taken by the tallest section in the two-line layout (canvas pixels), measured from
   * the bottom edge. A singer card placed above this does not cover the lyrics.
   */
  get tall() {
    if (this.dirty) this.build();
    return Math.max(
      0,
      ...this.slotH.map((m) => m.reduce((a, b) => a + b, 0) + (m.length - 1) * this.size * 0.2),
    );
  }
  dispose() {
    this.clear();
  }
}
