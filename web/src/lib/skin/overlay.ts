/**
 * Layer a skin on top of the user's own settings. No setting is changed here; turning the skin off
 * restores the original look.
 */
import type { Judge, Rank, Skin, SkinPart, UiPrefs } from '@/lib/api/types';
import { JUDGE } from '@/lib/ui/judge';

export type SoundName = 'select' | 'confirm' | 'countdown' | 'start' | 'result' | 'rank_up';
export const RANKS: Rank[] = ['sss_plus', 'sss', 'ss', 's', 'aaa', 'aa', 'a', 'b', 'c', 'd'];
export const JUDGES = ['perfect', 'great', 'good'] as const;
export const SOUNDS: SoundName[] = ['select', 'confirm', 'countdown', 'start', 'result', 'rank_up'];
/** Order of the switches, same as on the management page. */
export const PARTS: SkinPart[] = [
  'ranks',
  'judges',
  'stage_backgrounds',
  'list_background',
  'lyric_font',
  'sounds',
  'colors',
  'song_row',
  'lyrics',
  'pitch',
  'css',
];

/**
 * The parts used by the canvas and images. `UiPrefs` has no such fields; without a skin they all
 * look built-in.
 */
export type Draw = {
  ranks: Partial<Record<Rank, string>>;
  judges: Partial<Record<Judge, string>>;
  /** Judgement colors */
  judge: Record<Judge, string>;
  /** Notes not yet reached; null is white or the part color */
  note: string | null;
  noteWidth: number;
  /** Voice line; null is the singer's color */
  trail: string | null;
  trailWidth: number;
  glow: boolean;
  unsung: string | null;
  sung: string | null;
  outline: string | null;
  shadow: boolean;
  /** Stage background images, sorted by file name */
  stage: string[];
  /** Background image of the song list */
  list: string | null;
  sounds: Partial<Record<SoundName, string>>;
};
export interface Look extends UiPrefs {
  draw: Draw;
}
export const PLAIN: Draw = {
  ranks: {},
  judges: {},
  judge: JUDGE,
  note: null,
  noteWidth: 1,
  trail: null,
  trailWidth: 1,
  glow: true,
  unsung: null,
  sung: null,
  outline: null,
  shadow: true,
  stage: [],
  list: null,
  sounds: {},
};

/** The `ranks/s` of `ranks/s.png`. Each place has only one file. */
export const stem = (path: string) => path.replace(/\.[^./]*$/, '');
/** File URL. `rev` changes on every edit, so the content can be cached forever. */
export const fileOf = (s: Pick<Skin, 'id' | 'rev'>, path: string) =>
  `/api/v1/skins/${s.id}/at/${s.rev}/${path}`;
/** Name of the lyric font. `fontStack` recognizes this prefix. */
export const fontOf = (s: Pick<Skin, 'id' | 'rev'>) => `skin:${s.id}:${s.rev}`;
const list = (s: Skin, dir: string) =>
  s.files
    .filter((f) => f.path.startsWith(`${dir}/`))
    .map((f) => [stem(f.path).slice(dir.length + 1), fileOf(s, f.path)] as const);
const some = (o: object) => Object.values(o).some((v) => v !== null && v !== undefined);

/** Which parts this skin has, and how many files each part has. */
export function partsOf(s: Skin): Map<SkinPart, number> {
  const t = s.theme,
    back = list(s, 'backgrounds'),
    has: [SkinPart, number][] = [
      ['ranks', list(s, 'ranks').length],
      ['judges', list(s, 'judges').length],
      ['stage_backgrounds', back.filter(([n]) => n !== 'songs').length],
      ['list_background', back.filter(([n]) => n === 'songs').length],
      ['lyric_font', list(s, 'fonts').some(([n]) => n === 'lyrics') || t.font ? 1 : 0],
      ['sounds', list(s, 'sounds').length],
      [
        'colors',
        t.colors ? 5 : some({ a: t.radius_px, b: t.glass_opacity, c: t.glass_blur_px }) ? 1 : 0,
      ],
      ['song_row', t.song_row ? 1 : 0],
      ['lyrics', some(t.lyrics) ? 1 : 0],
      ['pitch', some(t.pitch) ? 1 : 0],
      ['css', s.css ? 1 : 0],
    ];
  return new Map(has.filter(([, n]) => n > 0));
}

export function overlay(ui: UiPrefs, s: Skin | null, off: readonly SkinPart[] = []): Look {
  if (!s) return { ...ui, draw: PLAIN };
  const on = (p: SkinPart) => !off.includes(p),
    t = s.theme,
    back = list(s, 'backgrounds'),
    theme = { ...ui.theme },
    lyrics = { ...ui.lyrics },
    pitch = { ...ui.pitch },
    draw: Draw = { ...PLAIN };
  if (on('ranks')) draw.ranks = Object.fromEntries(list(s, 'ranks'));
  if (on('judges')) draw.judges = Object.fromEntries(list(s, 'judges'));
  if (on('stage_backgrounds')) draw.stage = back.filter(([n]) => n !== 'songs').map(([, u]) => u);
  if (on('list_background')) draw.list = back.find(([n]) => n === 'songs')?.[1] ?? null;
  if (on('sounds')) draw.sounds = Object.fromEntries(list(s, 'sounds'));
  if (on('lyric_font'))
    theme.font = s.files.some((f) => stem(f.path) === 'fonts/lyrics')
      ? fontOf(s)
      : (t.font ?? theme.font);
  if (on('colors')) {
    if (t.colors) {
      theme.colors = [...t.colors];
      theme.preset = 'custom';
    }
    theme.radius_px = t.radius_px ?? theme.radius_px;
    theme.glass_opacity = t.glass_opacity ?? theme.glass_opacity;
    theme.glass_blur_px = t.glass_blur_px ?? theme.glass_blur_px;
  }
  if (on('song_row')) theme.song_row = t.song_row ?? theme.song_row;
  if (on('lyrics')) {
    const l = t.lyrics;
    lyrics.layout = l.layout ?? lyrics.layout;
    lyrics.scale = l.scale ?? lyrics.scale;
    lyrics.outline = l.outline ?? lyrics.outline;
    lyrics.idle_opacity = l.idle_opacity ?? lyrics.idle_opacity;
    draw.unsung = l.unsung ?? null;
    draw.sung = l.sung ?? null;
    draw.outline = l.outline_color ?? null;
    draw.shadow = l.shadow ?? true;
  }
  if (on('pitch')) {
    const p = t.pitch;
    pitch.style = p.style ?? pitch.style;
    draw.note = p.note ?? null;
    draw.noteWidth = p.note_width ?? 1;
    draw.trail = p.trail ?? null;
    draw.trailWidth = p.trail_width ?? 1;
    draw.glow = p.glow ?? true;
    draw.judge = {
      perfect: p.perfect ?? JUDGE.perfect,
      great: p.great ?? JUDGE.great,
      good: p.good ?? JUDGE.good,
      miss: JUDGE.miss,
    };
  }
  return { ...ui, theme, lyrics, pitch, draw };
}

/**
 * Skin CSS is never applied to these pages, so a broken skin can always be turned off, and signing
 * in and joining a room are not altered.
 */
export const bare = (path: string) => /^\/(settings|login|setup|r)(\/|$)/.test(path);
