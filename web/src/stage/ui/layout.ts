import type { LyricLayout, StageItem } from '@/lib/api/types';

export const ITEMS = ['song', 'singers', 'lane', 'lyrics', 'next', 'code', 'progress'] as const;
export type ItemId = (typeof ITEMS)[number];
export type Box = { visible: boolean; x: number; y: number; w: number; h: number };
export type Layout = Record<ItemId, Box>;
export type Shape = {
  portrait: boolean;
  layout: LyricLayout;
  laneHeight: number;
  /** Subtitles at the bottom of the video: move the lyrics up to avoid roughly the lowest fifth */
  raise?: boolean;
  /**
   * Live ranking on the left: the pitch area is shorter and the lyrics move down, leaving the
   * middle for it
   */
  board?: boolean;
};
const BOTTOM = 0.79;
const b = (x: number, y: number, w: number, h: number, visible = true): Box => ({
  x,
  y,
  w,
  h,
  visible,
});

/**
 * Positions without customization, which differ by orientation and lyric layout. Units are
 * fractions of the screen.
 */
export function defaults(s: Shape): Layout {
  const d = usual(s),
    { lyrics: l, lane } = d;
  if (!s.board) return d;
  const slim = {
    ...lane,
    y: 0.115,
    h: Math.min(lane.h, s.layout === 'on_pitch' ? 0.3 : s.portrait ? 0.24 : 0.2),
  };
  if (s.layout === 'scroll') return s.portrait ? d : { ...d, lyrics: { ...l, x: 0.27, w: 0.66 } };
  const h = Math.min(l.h, s.portrait ? 0.32 : 0.35);
  return { ...d, lane: slim, lyrics: { ...l, y: l.y + l.h - h, h } };
}
function usual(s: Shape): Layout {
  const d = plain(s);
  if (!s.raise) return d;
  const { lyrics: l, lane } = d;
  if (l.y + l.h <= BOTTOM) return d;
  // When the pitch area is too high, shorten it too, so the lyrics keep at least about a third of
  // the height.
  const top = Math.min(l.y, BOTTOM - (s.layout === 'on_pitch' ? 0.3 : 0.34)),
    room =
      lane.visible && lane.y + lane.h > top - 0.02
        ? { ...lane, h: Math.max(0.12, top - 0.02 - lane.y) }
        : lane;
  return { ...d, lane: room, lyrics: { ...l, y: top, h: BOTTOM - top } };
}
function plain({ portrait, layout, laneHeight }: Shape): Layout {
  if (portrait) {
    const lane = Math.min(0.3, laneHeight * 0.8),
      base = {
        song: b(0.045, 0.02, 0.91, 0.055),
        singers: b(0.045, 0.083, 0.91, 0.07),
        next: b(0.045, 0.155, 0.91, 0.028, false),
        code: b(0.045, 0.155, 0.91, 0.028, false),
        progress: b(0, 0.996, 1, 0.004),
      };
    if (layout === 'scroll')
      return { ...base, lane: b(0, 0.18, 1, lane, false), lyrics: b(0.045, 0.17, 0.91, 0.78) };
    if (layout === 'on_pitch')
      return { ...base, lane: b(0, 0.17, 1, 0.42), lyrics: b(0.045, 0.62, 0.91, 0.32) };
    return { ...base, lane: b(0, 0.18, 1, lane), lyrics: b(0.045, 0.2 + lane, 0.91, 0.74 - lane) };
  }
  const base = {
    song: b(0.03, 0.03, 0.4, 0.085),
    singers: b(0.47, 0.03, 0.5, 0.1),
    next: b(0.03, 0.118, 0.4, 0.035, false),
    code: b(0.47, 0.135, 0.5, 0.035, false),
    progress: b(0, 0.995, 1, 0.005),
  };
  if (layout === 'scroll')
    return { ...base, lane: b(0, 0.14, 1, laneHeight, false), lyrics: b(0.07, 0.15, 0.86, 0.79) };
  if (layout === 'on_pitch')
    return {
      ...base,
      lane: b(0, 0.14, 1, Math.max(0.42, laneHeight)),
      lyrics: b(0.06, 0.6, 0.88, 0.34),
    };
  return {
    ...base,
    lane: b(0, 0.14, 1, laneHeight),
    lyrics: b(
      0.06,
      Math.min(0.62, 0.2 + laneHeight),
      0.88,
      0.94 - Math.min(0.62, 0.2 + laneHeight),
    ),
  };
}
export const prefix = (s: Shape) =>
  (s.portrait ? 'p:' : '') + (s.layout === 'karaoke' ? '' : `${s.layout}:`);
const clamp = (x: number, a: number, z: number) => Math.min(z, Math.max(a, x));
export const MIN = { w: 0.08, h: 0.004 };
/** Keep elements from leaving the screen or shrinking out of sight. */
export const fit = (v: Box): Box => {
  const w = clamp(v.w, MIN.w, 1),
    h = clamp(v.h, MIN.h, 1);
  return { ...v, w, h, x: clamp(v.x, 0, 1 - w), y: clamp(v.y, 0, 1 - h) };
};
export function resolve(items: StageItem[], shape: Shape): Layout {
  const out = defaults(shape),
    p = prefix(shape);
  for (const i of ITEMS) {
    const own = items.find((x) => x.id === p + i);
    if (own && [own.x, own.y, own.w, own.h].every(Number.isFinite))
      out[i] = fit({ visible: own.visible, x: own.x, y: own.y, w: own.w, h: own.h });
  }
  return out;
}
const near = (a: Box, z: Box) =>
  a.visible === z.visible &&
  (['x', 'y', 'w', 'h'] as const).every((k) => Math.abs(a[k] - z[k]) < 0.001);
/**
 * Store only elements that differ from the default; settings for other orientations and layouts are
 * kept as is.
 */
export function store(items: StageItem[], shape: Shape, next: Layout): StageItem[] {
  const base = defaults(shape),
    p = prefix(shape),
    ids = new Set(ITEMS.map((i) => p + i));
  return [
    ...items.filter((x) => !ids.has(x.id)),
    ...ITEMS.filter((i) => !near(base[i], next[i])).map((i) => ({ id: p + i, ...next[i] })),
  ];
}

export type Preset = 'standard' | 'minimal' | 'lower';
export function preset(name: Preset, shape: Shape): Layout {
  const d = defaults(shape);
  if (name === 'standard') return d;
  if (name === 'minimal')
    return {
      ...d,
      song: { ...d.song, visible: false },
      singers: { ...d.singers, visible: false },
      lane: { ...d.lane, visible: false },
      progress: { ...d.progress, visible: false },
    };
  const h = shape.portrait ? 0.3 : 0.32;
  return {
    ...d,
    lane: { ...d.lane, y: 0.94 - h - d.lane.h - 0.02 },
    lyrics: { ...d.lyrics, y: 0.95 - h, h },
  };
}

/**
 * Snap when near the center lines, the borders or another element's edge. Returns the snapped
 * position and the guides to draw.
 */
export function snap(
  v: Box,
  others: Box[],
  px: { w: number; h: number },
  reach = 8,
): { box: Box; gx: number | null; gy: number | null } {
  const pull = (
    edges: number[],
    lines: number[],
    size: number,
  ): { d: number; line: number | null } => {
    let d = reach / size + 1e-9,
      best = { d: 0, line: null as number | null };
    for (const e of edges)
      for (const l of lines)
        if (Math.abs(l - e) < d) {
          d = Math.abs(l - e);
          best = { d: l - e, line: l };
        }
    return best;
  };
  const x = pull(
      [v.x, v.x + v.w / 2, v.x + v.w],
      [0, 0.03, 0.5, 0.97, 1, ...others.flatMap((o) => [o.x, o.x + o.w])],
      px.w,
    ),
    y = pull(
      [v.y, v.y + v.h / 2, v.y + v.h],
      [0, 0.03, 0.5, 0.97, 1, ...others.flatMap((o) => [o.y, o.y + o.h])],
      px.h,
    );
  return { box: fit({ ...v, x: v.x + x.d, y: v.y + y.d }), gx: x.line, gy: y.line };
}
/** Decide from the position whether text is aligned left, center or right. */
export const alignOf = (v: Box): 'left' | 'center' | 'right' => {
  const c = v.x + v.w / 2;
  return v.w > 0.85 ? 'left' : c < 0.42 ? 'left' : c > 0.58 ? 'right' : 'center';
};
