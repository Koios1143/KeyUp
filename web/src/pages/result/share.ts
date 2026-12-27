/**
 * Score share image. The layout calculation (shareLayout) is a pure, testable function; drawing
 * just follows the layout.
 */
import type { Performance, Profile, Song } from '@/lib/api/types';
import { fileUrl } from '@/lib/api/client';
import { lang, t } from '@/lib/i18n';
import { badgeLook, badgeName, GLYPH, SHAPE } from '@/lib/ui/card/badges';
import { tones } from '@/lib/ui/card/color';
import { fitName } from '@/lib/ui/card/name';
import { patternUrl, SLANT } from '@/lib/ui/card/pattern';
import { PARTS } from '../profile/stats';

export type ShareKind = 'wide' | 'tall';
export const SHARE_SIZE: Record<ShareKind, [number, number]> = {
  wide: [1200, 630],
  tall: [1080, 1920],
};
export type Measure = (text: string, size: number) => number;
export type Box = { x: number; y: number; w: number; h: number };
export type TextBlock = Box & { size: number; lines: string[]; lead: number };

/**
 * Line breaking: CJK by character, Latin by word; a word is split only when too long. Text beyond
 * the line limit ends with "…".
 */
export function wrap(
  text: string,
  max: number,
  lines: number,
  width: (s: string) => number,
): { lines: string[]; cut: boolean } {
  const parts = text.trim().match(/[\p{Script=Latin}\p{N}\p{P}]+\s*|\s+|./gu) ?? [],
    out: string[] = [];
  let cur = '';
  const push = (s: string) => {
    if (width((cur + s).trimEnd()) <= max || !cur) cur += s;
    else {
      out.push(cur.trimEnd());
      cur = s.trimStart();
    }
  };
  for (const p of parts) {
    if (width(p.trimEnd()) > max) for (const ch of p) push(ch);
    else push(p);
  }
  if (cur.trim()) out.push(cur.trimEnd());
  if (out.length <= lines) return { lines: out, cut: false };
  let last = out[lines - 1];
  while (last && width(`${last}…`) > max) last = [...last].slice(0, -1).join('');
  return { lines: [...out.slice(0, lines - 1), `${last}…`], cut: true };
}
/** Find the largest font size within the range that still fits. */
export function block(
  text: string,
  box: { x: number; y: number; w: number },
  from: number,
  to: number,
  lines: number,
  measure: Measure,
  lead = 1.18,
): TextBlock {
  let size = from,
    r = wrap(text, box.w, lines, (s) => measure(s, size));
  while (r.cut && size > to) {
    size = Math.max(to, size - 2);
    r = wrap(text, box.w, lines, (s) => measure(s, size));
  }
  return { ...box, size, lead: size * lead, lines: r.lines, h: r.lines.length * size * lead };
}
export type Layout = {
  w: number;
  h: number;
  art: Box;
  title: TextBlock;
  artist: TextBlock;
  rank: TextBlock;
  total: TextBlock;
  parts: Box[];
  card: Box;
  foot: Box;
};
export function shareLayout(
  kind: ShareKind,
  d: { title: string; artist: string; rank: string; total: string },
  measure: Measure,
): Layout {
  const [w, h] = SHARE_SIZE[kind];
  if (kind === 'wide') {
    const m = 56,
      card: Box = { x: m, y: h - m - 176, w: 598, h: 176 },
      title = block(d.title, { x: m, y: 50, w: 1088 }, 76, 44, 2, measure),
      artist = block(d.artist, { x: m, y: title.y + title.h + 6, w: 1088 }, 32, 26, 1, measure);
    const col = 720,
      cw = w - m - col,
      total = block(d.total, { x: col, y: h - m - 176 + 2, w: cw }, 112, 72, 1, measure, 1),
      rw = measure(d.rank, 74),
      tw = measure(d.total, total.size),
      pw = cw / 6;
    // Rank and score share a row; shrink the score if they do not fit.
    const room = cw - rw - 24,
      size = tw > room ? Math.floor((total.size * room) / tw) : total.size;
    return {
      w,
      h,
      art: { x: 0, y: 0, w, h },
      title,
      artist,
      card,
      rank: { x: col, y: card.y, w: rw, h: 104, size: 74, lead: 74, lines: [d.rank] },
      total: { ...total, x: col + rw + 24, y: card.y, w: room, h: 104, size },
      parts: PARTS.map((_, i) => ({ x: col + i * pw, y: card.y + 116, w: pw, h: 60 })),
      foot: { x: m, y: h - 44, w: w - m * 2, h: 24 },
    };
  }
  const m = 72,
    cw = w - m * 2,
    card: Box = { x: m, y: h - 330 - 100, w: cw, h: Math.round(cw / 3.4) },
    title = block(d.title, { x: m, y: 660, w: cw }, 104, 60, 2, measure),
    artist = block(d.artist, { x: m, y: title.y + title.h + 10, w: cw }, 42, 32, 1, measure);
  const top = artist.y + artist.h + 48,
    rw = measure(d.rank, 150),
    room = cw - rw - 36,
    base = 168,
    tw = measure(d.total, base),
    size = tw > room ? Math.floor((base * room) / tw) : base,
    py = top + 176 + 44,
    ph = (card.y - 56 - py) / 6;
  return {
    w,
    h,
    art: { x: 0, y: 0, w, h: 760 },
    title,
    artist,
    card,
    rank: { x: m, y: top, w: rw, h: 176, size: 150, lead: 150, lines: [d.rank] },
    total: { x: m + rw + 36, y: top, w: room, h: 176, size, lead: size, lines: [d.total] },
    parts: PARTS.map((_, i) => ({ x: m, y: py + i * ph, w: cw, h: ph })),
    foot: { x: m, y: h - 92, w: cw, h: 32 },
  };
}

export const FAMILY =
    '"Noto Sans TC Variable","Noto Sans SC Variable","Noto Sans JP Variable","Noto Sans KR Variable",sans-serif',
  fnt = (weight: number, size: number) => `${weight} ${size}px ${FAMILY}`;
export const rankText = (r: string) => (r === 'sss_plus' ? 'SSS+' : r.toUpperCase());
export const rankColor = (r: string) =>
  r.startsWith('sss')
    ? '#ffe08a'
    : r.startsWith('s')
      ? '#ffc48a'
      : r.startsWith('a')
        ? '#a9d4ff'
        : '#c9c9d0';
export const image = (src: string | null | undefined) =>
  new Promise<HTMLImageElement | null>((ok) => {
    if (!src) return ok(null);
    const i = new Image();
    i.onload = () => ok(i);
    i.onerror = () => ok(null);
    if (/^https?:/.test(src)) i.crossOrigin = 'anonymous';
    i.src = src;
  });
export function cover(
  g: CanvasRenderingContext2D,
  img: CanvasImageSource & { width: number; height: number },
  b: Box,
) {
  const iw = 'naturalWidth' in img ? (img.naturalWidth as number) : img.width,
    ih = 'naturalHeight' in img ? (img.naturalHeight as number) : img.height,
    s = Math.max(b.w / iw, b.h / ih);
  g.drawImage(img, b.x + (b.w - iw * s) / 2, b.y + (b.h - ih * s) / 2, iw * s, ih * s);
}
const alpha = (hex: string, a: number) =>
  `${hex}${Math.round(a * 255)
    .toString(16)
    .padStart(2, '0')}`;

/**
 * Landscape singer card with the same proportions as ProfileCard (internal unit 1 = 1% of the
 * width).
 */
export function drawCard(
  g: CanvasRenderingContext2D,
  p: Profile,
  b: Box,
  img: { art: HTMLImageElement | null; avatar: HTMLImageElement | null },
) {
  const u = b.w / 100,
    c = tones(p.card.color);
  g.save();
  g.beginPath();
  g.roundRect(b.x, b.y, b.w, b.h, 2.4 * u);
  g.clip();
  g.translate(b.x, b.y);
  g.fillStyle = c.deep;
  g.fillRect(0, 0, b.w, b.h);
  if (img.art) cover(g, img.art, { x: 0, y: 0, w: b.w, h: b.h });
  const sh = g.createLinearGradient(0, 0, b.w, 0);
  sh.addColorStop(0.4, alpha(c.deep, 0.94));
  sh.addColorStop(0.62, alpha(c.deep, 0.62));
  sh.addColorStop(0.84, alpha(c.deep, 0));
  g.fillStyle = sh;
  g.fillRect(0, 0, b.w, b.h);
  g.save();
  g.beginPath();
  g.moveTo(0, 0);
  g.lineTo(32 * u, 0);
  g.lineTo(32 * u - b.h * SLANT, b.h);
  g.lineTo(0, b.h);
  g.clip();
  g.fillStyle = c.base;
  g.fillRect(0, 0, 32 * u, b.h);
  if (img.avatar) cover(g, img.avatar, { x: 0, y: 0, w: 32 * u, h: b.h });
  else {
    g.fillStyle = c.ink;
    g.font = fnt(900, 17 * u);
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    g.fillText([...p.name.trim()][0]?.toUpperCase() ?? '?', 14.75 * u, b.h * 0.52);
  }
  g.restore();
  g.textAlign = 'left';
  g.textBaseline = 'alphabetic';
  const fit = fitName(p.name, 8.4),
    size = 7.2 * u * fit.scale,
    w = (s: string) => {
      g.font = fnt(900, size);
      return g.measureText(s).width;
    },
    name = wrap(p.name, 62 * u, fit.lines, w).lines,
    title = badgeName(p.title),
    full = name.length * size * 1.12 + (title ? 5.4 * u : 0) + 7.5 * u;
  let y = (b.h - full) / 2;
  g.fillStyle = '#fff';
  g.font = fnt(900, size);
  for (const l of name) {
    g.fillText(l, 33.5 * u, y + size * 0.93);
    y += size * 1.12;
  }
  if (title) {
    g.font = fnt(700, 3.5 * u);
    g.fillStyle = 'rgba(255,255,255,.86)';
    g.fillText(title, 31.9 * u, y + 4.3 * u);
    y += 5.4 * u;
  }
  y += 6.4 * u;
  let x = 30.3 * u;
  g.fillStyle = '#fff';
  if (p.role === 'guest') {
    g.font = fnt(900, 4.2 * u);
    g.fillText(t('profile.guest'), x, y);
    x += g.measureText(t('profile.guest')).width;
  } else {
    g.font = fnt(700, 3 * u);
    g.globalAlpha = 0.8;
    g.fillText(t('profile.lv'), x, y);
    g.globalAlpha = 1;
    x += g.measureText(t('profile.lv')).width + 0.8 * u;
    g.font = fnt(900, 4.2 * u);
    g.fillText(String(p.level), x, y);
    x += g.measureText(String(p.level)).width;
  }
  x += 3 * u;
  for (const id of p.card.badges.slice(0, 3)) {
    const k = badgeLook(id),
      s = (5 * u) / 48;
    g.save();
    g.translate(x, y - 4.1 * u);
    g.scale(s, s);
    g.fillStyle = c.light;
    g.fill(new Path2D(SHAPE[k.shape]));
    g.strokeStyle = g.fillStyle = c.deep;
    if (k.text) {
      g.font = fnt(900, [23, 21, 17, 14][Math.min(3, k.text.length - 1)]);
      g.textAlign = 'center';
      g.textBaseline = 'middle';
      g.fillText(k.text, 24, 25);
    } else if (k.glyph) {
      g.lineWidth = 2.8;
      g.lineCap = g.lineJoin = 'round';
      g.stroke(new Path2D(GLYPH[k.glyph]));
    }
    g.restore();
    x += 6.6 * u;
  }
  g.restore();
}
export async function renderShare(
  kind: ShareKind,
  perf: Performance,
  song: Song | null,
  profile: Profile | null,
  el: HTMLCanvasElement,
): Promise<void> {
  const s = perf.score!,
    rank = rankText(s.rank),
    total = s.total.toFixed(2),
    date = new Date(perf.sung_at).toLocaleDateString(lang()),
    names = PARTS.map((k) => t(`profile.part.${k}`));
  const all = [
    perf.song_title,
    perf.song_artist,
    rank,
    total,
    profile?.name,
    badgeName(profile?.title),
    date,
    ...names,
    t('profile.guest'),
    'Lv0123456789h',
  ].join('');
  const [art, pat, avatar] = (await Promise.all([
    image(song?.cover ? fileUrl(song.id, song.cover.path) : null),
    image(
      profile
        ? (profile.banner ?? patternUrl(profile.card.pattern, profile.card.color, profile.id))
        : null,
    ),
    image(profile?.avatar),
    ...[500, 700, 900].map((w) => document.fonts.load(fnt(w, 40), all).catch(() => [])),
  ])) as [HTMLImageElement | null, HTMLImageElement | null, HTMLImageElement | null];
  const [w, h] = SHARE_SIZE[kind];
  el.width = w;
  el.height = h;
  const g = el.getContext('2d')!,
    m: Measure = (x, size) => {
      g.font = fnt(900, size);
      return g.measureText(x).width;
    },
    L = shareLayout(kind, { title: perf.song_title, artist: perf.song_artist, rank, total }, m);
  g.fillStyle = '#060607';
  g.fillRect(0, 0, w, h);
  const tint = tones(song?.color);
  if (art) {
    g.save();
    g.beginPath();
    g.rect(0, 0, L.art.w, L.art.h);
    g.clip();
    cover(g, art, L.art);
    g.restore();
  } else {
    g.fillStyle = tint.dark;
    g.fillRect(0, 0, L.art.w, L.art.h);
  }
  const v = g.createLinearGradient(0, 0, 0, L.art.h);
  if (kind === 'wide') {
    v.addColorStop(0, 'rgba(6,6,7,.62)');
    v.addColorStop(0.45, 'rgba(6,6,7,.74)');
    v.addColorStop(1, 'rgba(6,6,7,.95)');
  } else {
    v.addColorStop(0, 'rgba(6,6,7,.05)');
    v.addColorStop(0.5, 'rgba(6,6,7,.2)');
    v.addColorStop(0.86, 'rgba(6,6,7,.92)');
    v.addColorStop(1, '#060607');
  }
  g.fillStyle = v;
  g.fillRect(0, 0, w, L.art.h);
  const put = (b: TextBlock, weight: number, fill: string) => {
    g.font = fnt(weight, b.size);
    g.fillStyle = fill;
    g.textAlign = 'left';
    g.textBaseline = 'alphabetic';
    b.lines.forEach((l, i) => g.fillText(l, b.x, b.y + i * b.lead + b.size * 0.98));
  };
  put(L.title, 900, '#fff');
  put(L.artist, 700, 'rgba(255,255,255,.82)');
  const mid = L.rank.y + L.rank.h / 2,
    line = (b: TextBlock, fill: string) => {
      g.font = fnt(900, b.size);
      g.fillStyle = fill;
      g.textBaseline = 'alphabetic';
      g.fillText(b.lines[0], b.x, mid + L.total.size * 0.36);
    };
  line(L.rank, rankColor(s.rank));
  line(L.total, '#fff');
  L.parts.forEach((b, i) => {
    const n = Math.round(s.breakdown[PARTS[i]]);
    if (kind === 'wide') {
      g.fillStyle = '#fff';
      g.font = fnt(900, 30);
      g.fillText(String(n), b.x, b.y + 28);
      g.fillStyle = 'rgba(255,255,255,.72)';
      g.font = fnt(700, 18);
      g.fillText(names[i], b.x, b.y + 54);
    } else {
      const y = b.y + b.h / 2,
        x0 = b.x + 170,
        bw = b.w - 170 - 90;
      g.textBaseline = 'middle';
      g.fillStyle = 'rgba(255,255,255,.86)';
      g.font = fnt(700, 34);
      g.fillText(names[i], b.x, y);
      g.fillStyle = 'rgba(255,255,255,.14)';
      g.fillRect(x0, y - 7, bw, 14);
      g.fillStyle = tones(profile?.card.color).base;
      g.beginPath();
      g.roundRect(x0, y - 7, Math.max(4, (bw * n) / 100), 14, [0, 6, 6, 0]);
      g.fill();
      g.fillStyle = '#fff';
      g.font = fnt(900, 38);
      g.textAlign = 'right';
      g.fillText(String(n), b.x + b.w, y);
      g.textAlign = 'left';
      g.textBaseline = 'alphabetic';
    }
  });
  if (profile) drawCard(g, profile, L.card, { art: pat, avatar });
  g.fillStyle = 'rgba(255,255,255,.72)';
  g.font = fnt(500, kind === 'wide' ? 18 : 28);
  g.textAlign = 'right';
  g.textBaseline = 'alphabetic';
  g.fillText(date, L.foot.x + L.foot.w, L.foot.y + L.foot.h);
  g.textAlign = 'left';
}
