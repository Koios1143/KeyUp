import type { Lang, Line, LyricPrefs } from '@/lib/api/types';
import { fontStack } from '@/lib/ui/lyricFont';
import { lineLang, readings } from '@/lib/ui/reading';
import { canBreak, fillX, wrap, type Cell } from '../chart/lyrics';

export { fontStack, lineLang };
/**
 * Web fonts load in files by character, so the needed characters must be requested before drawing
 * to canvas.
 */
export async function loadFonts(lines: Line[], lang: Lang, font?: string): Promise<void> {
  const text =
    [
      ...new Set(
        lines
          .flatMap((l) => [
            ...l.tokens.map((t) => t.text + (t.ruby ?? '') + (t.roman ?? '')),
            ...Object.values(l.translations),
          ])
          .join(''),
      ),
    ].join('') +
    '間奏0123456789' +
    (lang === 'zh'
      ? 'ㄅㄆㄇㄈㄉㄊㄋㄌㄍㄎㄏㄐㄑㄒㄓㄔㄕㄖㄗㄘㄙㄚㄛㄜㄝㄞㄟㄠㄡㄢㄣㄤㄥㄦㄧㄨㄩˊˇˋ˙'
      : '');
  const fams = [
    ...(font?.startsWith('skin:') ? [`"${font}"`] : []),
    ...fontStack(lang).split(', ').slice(0, 3),
  ];
  await Promise.all(
    fams.flatMap((f) =>
      [500, 700, 900].map((w) => document.fonts.load(`${w} 40px ${f}`, text).catch(() => [])),
    ),
  );
}

export type Style = {
  size: number;
  max: number;
  stack: string;
  lang: Lang;
  ruby: LyricPrefs['ruby'];
  chinese: LyricPrefs['chinese_reading'];
  roman: boolean;
  translation: string | null;
  idle: number;
  outline: number;
  color: string;
  /**
   * Unsung text, outline and shadow; white text with a black outline and shadow when not specified
   */
  unsung?: string | null;
  edge?: string | null;
  shadow?: boolean;
  minRows: number;
  align: 'left' | 'center' | 'right';
};
type Glyph = {
  text: string;
  x: number;
  w: number;
  tw: number;
  ruby: string;
  rw: number;
  roman: string;
  ow: number;
};
type Row = {
  y: number;
  h: number;
  base: number;
  x0: number;
  x1: number;
  cells: Cell[];
  glyphs: Glyph[];
  size: number;
};
let pad: CanvasRenderingContext2D | null = null;
const measure = () => (pad ??= document.createElement('canvas').getContext('2d')!);

/**
 * The layout and two bitmaps (unsung, sung) of one lyric line. Each frame only needs to blit them,
 * without laying out again.
 */
export class LineArt {
  /** With line timing only, the whole line fades in together after it starts. */
  readonly whole: boolean;
  readonly rows: Row[] = [];
  readonly width: number;
  readonly height: number;
  private idle: HTMLCanvasElement | null = null;
  private sung: HTMLCanvasElement | null = null;
  private trans: { text: string; y: number; x: number }[] = [];
  private readonly bleed: number;
  private tf = 0;
  constructor(
    readonly line: Line,
    readonly style: Style,
  ) {
    const s = style,
      g = measure(),
      size = s.size,
      tk = line.tokens,
      lang = lineLang(line, s.lang),
      up = readings(line, s.lang, { ruby: s.ruby, chinese_reading: s.chinese });
    this.whole =
      tk.length > 0 && tk.every((x) => x.start_ms === tk[0].start_ms && x.end_ms <= x.start_ms);
    this.bleed = Math.ceil(size * 0.34);
    const showRuby = up.some(Boolean),
      showRoman = s.roman && !(lang === 'ko' && showRuby) && tk.some((t) => t.roman),
      fr = size * 0.32,
      fo = Math.max(size * 0.27, 1);
    const main = `900 ${size}px ${s.stack}`,
      small = `700 ${fr}px ${s.stack}`,
      rom = `500 ${fo}px ${s.stack}`;
    g.font = main;
    const tw = tk.map((t) => g.measureText(t.text).width);
    g.font = small;
    const rw = up.map((r) => (r ? g.measureText(r).width : 0));
    g.font = rom;
    const ow = tk.map((t) => (showRoman && t.roman ? g.measureText(t.roman).width : 0));
    const w = tk.map((_, i) =>
        Math.max(
          tw[i],
          rw[i] ? rw[i] + size * (lang === 'zh' ? 0.16 : 0.05) : 0,
          ow[i] ? ow[i] + size * 0.12 : 0,
        ),
      ),
      fit = wrap(
        tk.map((t, i) => ({ width: w[i], breakable: canBreak(t.text, tk[i + 1]?.text) })),
        s.max,
        0.8,
        s.minRows,
      ),
      k = fit.scale;
    const hr = showRuby ? fr * 1.25 : 0,
      hm = size * 1.2,
      ho = showRoman ? fo * 1.35 : 0,
      row = (hr + hm + ho) * k;
    let widest = 0,
      y = 0;
    for (const [a, b] of fit.rows) {
      const total = w.slice(a, b).reduce((x, v) => x + v, 0) * k;
      widest = Math.max(widest, total);
      const cells: Cell[] = [],
        glyphs: Glyph[] = [];
      let x = 0;
      for (let i = a; i < b; i++) {
        const t = tk[i],
          ww = w[i] * k;
        cells.push({ a: t.start_ms, b: t.end_ms, x0: x, x1: x + ww });
        glyphs.push({
          text: t.text,
          x,
          w: ww,
          tw: tw[i],
          ruby: up[i] ?? '',
          rw: rw[i],
          roman: ow[i] ? t.roman! : '',
          ow: ow[i],
        });
        x += ww;
      }
      this.rows.push({
        y,
        h: row,
        base: (hr + size * 0.98) * k,
        x0: 0,
        x1: total,
        cells,
        glyphs,
        size: k,
      });
      y += row;
    }
    const tr =
      s.translation && s.translation !== lang && !(s.translation.startsWith('zh') && lang === 'zh')
        ? line.translations[s.translation]
        : undefined;
    if (tr) {
      this.tf = Math.max(size * 0.3, 1);
      g.font = `500 ${this.tf}px ${s.stack}`;
      const words = tr.match(/[\u3040-\u9fff]|[^\s\u3040-\u9fff]+\s*|\s+/g) ?? [tr],
        parts = wrap(
          words.map((x, i) => ({
            width: g.measureText(x).width,
            breakable: canBreak(x, words[i + 1]),
          })),
          s.max,
          0.9,
          3,
        );
      y += size * 0.06;
      for (const [a, b] of parts.rows) {
        const text = words.slice(a, b).join('').trim();
        this.trans.push({ text, y: y + this.tf * 1.05, x: g.measureText(text).width });
        widest = Math.max(widest, this.trans[this.trans.length - 1].x);
        y += this.tf * 1.4;
      }
    }
    this.width = Math.min(widest, s.max);
    this.height = y;
    const off = (n: number) =>
      s.align === 'left' ? 0 : s.align === 'right' ? this.width - n : (this.width - n) / 2;
    for (const r of this.rows) {
      const o = off(r.x1);
      r.x0 = o;
      r.x1 += o;
      for (const c of r.cells) {
        c.x0 += o;
        c.x1 += o;
      }
      for (const q of r.glyphs) q.x += o;
    }
    for (const t of this.trans) t.x = off(t.x);
  }
  get painted() {
    return !!this.idle;
  }
  /** Left edge of the text (for aligning the countdown dots). */
  get left() {
    return this.rows[0]?.x0 ?? 0;
  }
  paint() {
    if (this.idle) return;
    const { style: s, bleed: b } = this,
      W = Math.ceil(this.width + b * 2),
      H = Math.ceil(this.height + b * 2),
      make = () => {
        const c = document.createElement('canvas');
        c.width = W;
        c.height = H;
        return c;
      },
      idle = make(),
      sung = make();
    const all = (
      g: CanvasRenderingContext2D,
      dx: number,
      mode: 'fill' | 'stroke',
      trans: boolean,
    ) => {
      const put = (t: string, x: number, y: number) =>
        mode === 'fill' ? g.fillText(t, x, y) : g.strokeText(t, x, y);
      for (const r of this.rows)
        for (const q of r.glyphs) {
          const k = r.size,
            y = b + r.y + r.base,
            z = s.size * k;
          g.font = `900 ${z}px ${s.stack}`;
          if (mode === 'stroke') g.lineWidth = z * 0.035 * s.outline;
          put(q.text, b + q.x + (q.w - q.tw * k) / 2 + dx, y);
          if (q.ruby) {
            g.font = `700 ${z * 0.32}px ${s.stack}`;
            if (mode === 'stroke') g.lineWidth = z * 0.02 * s.outline;
            put(q.ruby, b + q.x + (q.w - q.rw * k) / 2 + dx, y - z * 0.94);
          }
          if (q.roman) {
            g.font = `500 ${z * 0.27}px ${s.stack}`;
            if (mode === 'stroke') g.lineWidth = z * 0.016 * s.outline;
            put(q.roman, b + q.x + (q.w - q.ow * k) / 2 + dx, y + z * 0.46);
          }
        }
      if (trans) {
        g.font = `500 ${this.tf}px ${s.stack}`;
        if (mode === 'stroke') g.lineWidth = this.tf * 0.05 * s.outline;
        for (const t of this.trans) put(t.text, b + t.x + dx, b + t.y);
      }
    };
    const g = idle.getContext('2d')!,
      h = sung.getContext('2d')!;
    g.lineJoin = h.lineJoin = 'round';
    g.strokeStyle = h.strokeStyle = s.edge ?? 'rgba(0,0,0,.85)';
    // The shadow is drawn separately, so it does not fade because unsung text is translucent. When
    // WebKit computes blur on the GPU, leftover frames occasionally bleed in and black squares
    // appear behind the text, so this step does not use the GPU; since it is blurred anyway,
    // computing it at a smaller size is what makes it fast enough.
    if (s.shadow !== false) {
      const z = Math.min(1, 40 / s.size),
        shade = document.createElement('canvas');
      shade.width = Math.ceil(W * z);
      shade.height = Math.ceil(H * z);
      const d = shade.getContext('2d', { willReadFrequently: true })!;
      d.scale(z, z);
      d.shadowColor = 'rgba(0,0,0,.62)';
      d.shadowOffsetX = W * 2 * z;
      d.shadowOffsetY = s.size * 0.025 * z;
      d.fillStyle = '#000';
      for (const blur of [0.17, 0.04]) {
        d.shadowBlur = s.size * blur * z;
        all(d, -W * 2, 'fill', true);
      }
      g.drawImage(shade, 0, 0, shade.width / z, shade.height / z);
      shade.width = shade.height = 0;
    }
    if (s.outline > 0) {
      all(g, 0, 'stroke', true);
      all(h, 0, 'stroke', false);
    }
    g.globalCompositeOperation = 'source-over';
    g.fillStyle = s.unsung ?? '#fff';
    g.globalAlpha = s.idle;
    const t = this.trans;
    this.trans = [];
    all(g, 0, 'fill', true);
    this.trans = t;
    g.globalAlpha = 1;
    if (t.length) {
      g.fillStyle = 'rgba(255,255,255,.86)';
      g.font = `500 ${this.tf}px ${s.stack}`;
      for (const q of t) g.fillText(q.text, b + q.x, b + q.y);
    }
    h.fillStyle = s.color;
    all(h, 0, 'fill', false);
    this.idle = idle;
    this.sung = sung;
  }
  /** The visibly distinct state of the picture; if it is the same, there is no need to redraw. */
  stamp(t: number): string {
    return this.whole
      ? String(Math.round(Math.min(1, Math.max(0, (t - this.line.start_ms) / 180)) * 60))
      : this.rows.map((r) => Math.round(fillX(r.cells, t))).join(',');
  }
  free() {
    for (const c of [this.idle, this.sung]) if (c) c.width = c.height = 0;
    this.idle = this.sung = null;
  }
  draw(g: CanvasRenderingContext2D, x: number, y: number, t: number, alpha: number, zoom = 1) {
    if (!this.idle || alpha <= 0.004) return;
    const b = this.bleed,
      idle = this.idle,
      sung = this.sung!;
    g.globalAlpha = alpha;
    g.drawImage(idle, x - b * zoom, y - b * zoom, idle.width * zoom, idle.height * zoom);
    if (this.whole) {
      const k = Math.min(1, Math.max(0, (t - this.line.start_ms) / 180));
      if (k > 0) {
        g.globalAlpha = alpha * k;
        g.drawImage(sung, x - b * zoom, y - b * zoom, sung.width * zoom, sung.height * zoom);
      }
      g.globalAlpha = 1;
      return;
    }
    for (const [i, r] of this.rows.entries()) {
      const to = fillX(r.cells, t);
      if (to <= r.x0) continue;
      const end = to >= r.x1 - 0.5,
        sx = 0,
        sw = Math.min(sung.width, end ? sung.width : b + to),
        sy = i ? Math.round(b + r.y) : 0,
        sh = (i === this.rows.length - 1 ? sung.height : Math.round(b + r.y + r.h)) - sy;
      g.drawImage(sung, sx, sy, sw, sh, x - b * zoom, y + (sy - b) * zoom, sw * zoom, sh * zoom);
    }
    g.globalAlpha = 1;
  }
}
