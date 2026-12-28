/**
 * Color and style fields in the editor. Each one may be left out, in which case everyone's own
 * setting is used.
 */
import type { Look } from '@/lib/skin/overlay';
import { LYRIC_FONTS } from '@/lib/ui/lyricFont';
import { LIMITS } from '../settings/theme';
import { LOOKS } from '../songs/look';

type Base = {
  group: 'theme' | 'lyrics' | 'pitch';
  key: string;
  /** Name in `skin.ed` */
  name: string;
  /** Value filled in when first opened */
  from: (l: Look) => unknown;
};
export type Field = Base &
  (
    | { kind: 'colors' | 'color' | 'flag' }
    | { kind: 'range'; min: number; max: number; step: number; unit: 'percent' | 'px' }
    | { kind: 'pick'; of: readonly string[]; word: 'font' | 'song_row' | 'layout' | 'style' }
  );
const range = ([min, max]: readonly [number, number], step: number, unit: 'percent' | 'px') => ({
  kind: 'range' as const,
  min,
  max,
  step,
  unit,
});
export const FIELDS: Field[] = [
  {
    group: 'theme',
    key: 'colors',
    name: 'colors',
    kind: 'colors',
    from: (l) => [...l.theme.colors],
  },
  {
    group: 'theme',
    key: 'radius_px',
    name: 'radius',
    ...range(LIMITS.radius_px, 1, 'px'),
    from: (l) => l.theme.radius_px,
  },
  {
    group: 'theme',
    key: 'glass_opacity',
    name: 'glass',
    ...range(LIMITS.glass_opacity, 0.01, 'percent'),
    from: (l) => l.theme.glass_opacity,
  },
  {
    group: 'theme',
    key: 'glass_blur_px',
    name: 'blur',
    ...range(LIMITS.glass_blur_px, 1, 'px'),
    from: (l) => l.theme.glass_blur_px,
  },
  {
    group: 'theme',
    key: 'song_row',
    name: 'row',
    kind: 'pick',
    of: LOOKS,
    word: 'song_row',
    from: (l) => l.theme.song_row,
  },
  {
    group: 'theme',
    key: 'font',
    name: 'font',
    kind: 'pick',
    of: LYRIC_FONTS,
    word: 'font',
    from: (l) =>
      (LYRIC_FONTS as readonly string[]).includes(l.theme.font) ? l.theme.font : 'noto-sans',
  },
  {
    group: 'lyrics',
    key: 'layout',
    name: 'layout',
    kind: 'pick',
    of: ['karaoke', 'scroll', 'on_pitch'],
    word: 'layout',
    from: (l) => l.lyrics.layout,
  },
  {
    group: 'lyrics',
    key: 'scale',
    name: 'scale',
    ...range(LIMITS.scale, 0.05, 'percent'),
    from: (l) => l.lyrics.scale,
  },
  {
    group: 'lyrics',
    key: 'sung',
    name: 'sung',
    kind: 'color',
    from: (l) => l.draw.sung ?? l.theme.colors[0],
  },
  {
    group: 'lyrics',
    key: 'unsung',
    name: 'unsung',
    kind: 'color',
    from: (l) => l.draw.unsung ?? '#ffffff',
  },
  {
    group: 'lyrics',
    key: 'idle_opacity',
    name: 'idle',
    ...range(LIMITS.idle_opacity, 0.01, 'percent'),
    from: (l) => l.lyrics.idle_opacity,
  },
  {
    group: 'lyrics',
    key: 'outline',
    name: 'outline',
    ...range(LIMITS.outline, 0.5, 'px'),
    from: (l) => l.lyrics.outline,
  },
  {
    group: 'lyrics',
    key: 'outline_color',
    name: 'outline_color',
    kind: 'color',
    from: (l) => l.draw.outline ?? '#000000',
  },
  { group: 'lyrics', key: 'shadow', name: 'shadow', kind: 'flag', from: () => true },
  {
    group: 'pitch',
    key: 'style',
    name: 'line',
    kind: 'pick',
    of: ['line', 'curve', 'dots', 'bars', 'off'],
    word: 'style',
    from: (l) => l.pitch.style,
  },
  {
    group: 'pitch',
    key: 'note',
    name: 'note',
    kind: 'color',
    from: (l) => l.draw.note ?? '#ffffff',
  },
  {
    group: 'pitch',
    key: 'note_width',
    name: 'note_width',
    ...range([0.4, 2.5], 0.1, 'percent'),
    from: () => 1,
  },
  {
    group: 'pitch',
    key: 'trail',
    name: 'trail',
    kind: 'color',
    from: (l) => l.draw.trail ?? l.theme.colors[0],
  },
  {
    group: 'pitch',
    key: 'trail_width',
    name: 'trail_width',
    ...range([0.4, 2.5], 0.1, 'percent'),
    from: () => 1,
  },
  { group: 'pitch', key: 'glow', name: 'glow', kind: 'flag', from: () => true },
  {
    group: 'pitch',
    key: 'perfect',
    name: 'perfect',
    kind: 'color',
    from: (l) => l.draw.judge.perfect,
  },
  { group: 'pitch', key: 'great', name: 'great', kind: 'color', from: (l) => l.draw.judge.great },
  { group: 'pitch', key: 'good', name: 'good', kind: 'color', from: (l) => l.draw.judge.good },
];
