/**
 * Choices on the export screen: what output, which segment, video look, volumes and each person's
 * voice. Remembered on this device.
 */
import type { TakeFormat } from '@/lib/api/types/TakeFormat';
import type { Take } from '@/lib/api/types/Take';
import type { TakeMix } from '@/lib/api/types/TakeMix';
import { PRESETS, presetFx, type BuiltIn } from '@/lib/ui/voice-fx/fx';
import { fromDb } from './envelope';
import type { Cut, Range } from './range';
import type { Res, Shape } from './timing';

/** A video of the whole song, a short video clip, or audio only. */
export type Kind = 'song' | 'clip' | 'sound';
/** Lyric size; null is the same as the stage. */
export type Size = 'small' | 'medium' | 'large';
/**
 * Lyrics position. Side by side is picture on the left and lyrics on the right, which fits only
 * landscape.
 */
export type Place = 'bottom' | 'middle' | 'side';
/**
 * Auto is the video or cover; blur keeps only the colors; your own picture is stored in this
 * browser (`backdrop.svelte.ts`).
 */
export type Back = 'auto' | 'blur' | 'own';
export type Look = {
  shape: Shape;
  size: Size | null;
  place: Place;
  /** Romaji; null is the same as the stage */
  roman: boolean | null;
  /** Also show romaji for words that already have a kana reading */
  both: boolean;
  back: Back;
  /** How much to darken your own picture, 0 to `MAX_DIM` */
  dim: number;
  /** Singer cards */
  card: boolean;
  /** Pitch guide */
  lane: boolean;
  /** Score */
  score: boolean;
  /** Ending results */
  end: boolean;
  res: Res;
  fps: 30 | 60;
};
/** Volumes are multipliers; `fill` fills lines without a recording with the original vocals. */
export type Levels = { instrumental: number; backing: number; lead: number; fill: boolean };
/**
 * `level` 1 is the volume suggested by the server (`gain_db`). Positive `delay` makes the voice
 * later, in milliseconds.
 */
export type VoiceSet = { level: number; mute: boolean; delay: number; fx: 'same' | BuiltIn };
/**
 * Shape, ending and lyrics position remembered separately for whole songs and clips; the rest of
 * the look is shared.
 */
export type Form = Pick<Look, 'shape' | 'end' | 'place'>;
export type Still = 'png' | 'jpeg';
export type Choices = {
  kind: Kind;
  /** The current look, with `forms` already applied */
  look: Look;
  forms: Record<'song' | 'clip', Form>;
  levels: Levels;
  voices: Record<string, VoiceSet>;
  /**
   * The range chosen for each output kind of this performance; null is the whole song, absent means
   * not chosen yet
   */
  ranges: Partial<Record<Kind, Range | null>>;
  /** Fades at the cut ends */
  fade: boolean;
  /** Format for audio only */
  format: TakeFormat;
  still: Still;
};

export const DEFAULT_LOOK: Look = {
  shape: 'wide',
  size: null,
  place: 'bottom',
  roman: null,
  both: false,
  back: 'auto',
  dim: 0.4,
  card: true,
  lane: false,
  score: false,
  end: true,
  res: 1080,
  fps: 30,
};
export const DEFAULT_FORMS: Choices['forms'] = {
  song: { shape: 'wide', end: true, place: 'bottom' },
  clip: { shape: 'tall', end: false, place: 'bottom' },
};
export const DEFAULT_LEVELS: Levels = { instrumental: 0.8, backing: 0.5, lead: 0, fill: true };
export const DEFAULT_VOICE: VoiceSet = { level: 1, mute: false, delay: 0, fx: 'same' };
export const MAX_LEVEL = 1.5,
  MAX_VOICE = 2,
  MAX_DELAY = 500,
  MAX_DIM = 0.8;
export const SCALE: Record<Size, number> = { small: 0.8, medium: 1, large: 1.25 };
/** Which one is closest to the stage's size. */
export const sizeNear = (scale: number): Size =>
  scale < 0.9 ? 'small' : scale > 1.12 ? 'large' : 'medium';
export const placeOf = (l: Pick<Look, 'place' | 'shape'>): Place =>
  l.place === 'side' && l.shape !== 'wide' ? 'bottom' : l.place;

const PLACES = ['bottom', 'middle', 'side'] as const;
const num = (v: unknown, d: number, a: number, z: number) =>
    typeof v === 'number' && Number.isFinite(v) ? Math.max(a, Math.min(z, v)) : d,
  flag = (v: unknown, d: boolean) => (typeof v === 'boolean' ? v : d),
  one = <T>(v: unknown, list: readonly T[], d: T) => (list.includes(v as T) ? (v as T) : d);
type Loose<T> = { [K in keyof T]?: unknown } | null | undefined;
export const cleanLook = (x: Loose<Look>, d = DEFAULT_LOOK): Look => ({
  shape: one(x?.shape, ['wide', 'tall', 'square'] as const, d.shape),
  size: one(x?.size, ['small', 'medium', 'large'] as const, d.size as Size),
  place: one(x?.place, PLACES, d.place),
  roman: flag(x?.roman, d.roman as boolean),
  both: flag(x?.both, d.both),
  back: one(x?.back, ['auto', 'blur', 'own'] as const, d.back),
  dim: num(x?.dim, d.dim, 0, MAX_DIM),
  card: flag(x?.card, d.card),
  lane: flag(x?.lane, d.lane),
  score: flag(x?.score, d.score),
  end: flag(x?.end, d.end),
  res: one(x?.res, [1080, 720] as const, d.res),
  fps: one(x?.fps, [30, 60] as const, d.fps),
});
export const cleanLevels = (x: Loose<Levels>): Levels => {
  const d = DEFAULT_LEVELS;
  return {
    instrumental: num(x?.instrumental, d.instrumental, 0, MAX_LEVEL),
    backing: num(x?.backing, d.backing, 0, MAX_LEVEL),
    lead: num(x?.lead, d.lead, 0, MAX_LEVEL),
    fill: flag(x?.fill, d.fill),
  };
};
export const cleanVoice = (x: Loose<VoiceSet>): VoiceSet => ({
  level: num(x?.level, 1, 0, MAX_VOICE),
  mute: flag(x?.mute, false),
  delay: Math.round(num(x?.delay, 0, -MAX_DELAY, MAX_DELAY)),
  fx: one(x?.fx, ['same', ...PRESETS] as const, 'same'),
});

const cleanForm = (x: Loose<Form>, d: Form): Form => ({
  shape: one(x?.shape, ['wide', 'tall', 'square'] as const, d.shape),
  end: flag(x?.end, d.end),
  place: one(x?.place, PLACES, d.place),
});
const cleanRange = (x: unknown): Range | null | undefined =>
  x === null
    ? null
    : Array.isArray(x) &&
        x.length === 2 &&
        x.every((v) => Number.isFinite(v)) &&
        x[0] >= 0 &&
        x[1] > x[0]
      ? [x[0], x[1]]
      : undefined;
const cleanRanges = (x: Loose<Record<Kind, unknown>>): Choices['ranges'] =>
  Object.fromEntries(
    (['song', 'clip', 'sound'] as const).flatMap((k) => {
      const r = cleanRange(x?.[k]);
      return r === undefined ? [] : [[k, r]];
    }),
  );
export const formOf = (k: Kind, f: Choices['forms']): Form => f[k === 'clip' ? 'clip' : 'song'];

const KEY = 'kara_export',
  TAKES = 'kara_export_takes',
  KEEP = 20;
type Saved = { id: string; voices: Record<string, VoiceSet>; ranges?: Choices['ranges'] }[];
const read = (k: string): unknown => {
    try {
      return JSON.parse(localStorage.getItem(k) ?? 'null');
    } catch {
      return null;
    }
  },
  write = (k: string, v: unknown) => {
    try {
      localStorage.setItem(k, JSON.stringify(v));
    } catch {
      /* Private browsing or out of space */
    }
  };
const takes = (): Saved => {
  const x = read(TAKES);
  return Array.isArray(x)
    ? x.filter((y) => typeof y?.id === 'string' && y.voices && typeof y.voices === 'object')
    : [];
};
export function defaults(take: Pick<Take, 'voices'>, kind: Kind = 'song'): Choices {
  return {
    kind,
    look: { ...DEFAULT_LOOK, ...formOf(kind, DEFAULT_FORMS) },
    forms: DEFAULT_FORMS,
    ranges: {},
    fade: true,
    format: 'm4a',
    still: 'png',
    levels: { ...DEFAULT_LEVELS },
    voices: Object.fromEntries(take.voices.map((v) => [v.performance_id, { ...DEFAULT_VOICE }])),
  };
}
/**
 * Look and backing volumes carry over every time; the range and each person's adjustments belong
 * only to that performance.
 */
export function restore(take: Pick<Take, 'id' | 'voices'>): Choices {
  const g = read(KEY) as
      | (Loose<Omit<Choices, 'look' | 'levels' | 'forms'>> & {
          look?: Loose<Look>;
          levels?: Loose<Levels>;
          forms?: Record<string, Loose<Form>>;
        })
      | null,
    mine = takes().find((x) => x.id === take.id),
    own = mine?.voices ?? {},
    kind = one(g?.kind, ['song', 'clip', 'sound'] as const, 'song'),
    forms = {
      song: cleanForm(g?.forms?.song, DEFAULT_FORMS.song),
      clip: cleanForm(g?.forms?.clip, DEFAULT_FORMS.clip),
    };
  return {
    kind,
    forms,
    look: { ...cleanLook(g?.look), ...formOf(kind, forms) },
    ranges: cleanRanges(mine?.ranges),
    fade: flag(g?.fade, true),
    format: one(g?.format, ['m4a', 'flac'] as const, 'm4a'),
    still: one(g?.still, ['png', 'jpeg'] as const, 'png'),
    levels: cleanLevels(g?.levels),
    voices: Object.fromEntries(
      take.voices.map((v) => [v.performance_id, cleanVoice(own[v.performance_id])]),
    ),
  };
}
export function remember(take: Pick<Take, 'id'>, c: Choices) {
  write(KEY, {
    kind: c.kind,
    look: c.look,
    forms: c.forms,
    levels: c.levels,
    fade: c.fade,
    format: c.format,
    still: c.still,
  });
  const rest = takes().filter((x) => x.id !== take.id),
    changed =
      Object.values(c.voices).some(
        (v) => JSON.stringify(cleanVoice(v)) !== JSON.stringify(DEFAULT_VOICE),
      ) || Object.keys(c.ranges).length > 0;
  write(
    TAKES,
    (changed ? [{ id: take.id, voices: c.voices, ranges: c.ranges }, ...rest] : rest).slice(
      0,
      KEEP,
    ),
  );
}
export const fxOf = (v: VoiceSet) => (v.fx === 'same' ? null : presetFx(v.fx));
export function toMix(
  take: Pick<Take, 'voices' | 'fill'>,
  c: Choices,
  format: TakeFormat,
  cut: Cut | null = null,
): TakeMix {
  return {
    instrumental: c.levels.instrumental,
    backing: c.levels.backing,
    lead: c.levels.lead,
    fill: c.levels.fill && take.fill.length > 0,
    format,
    start_ms: cut?.from || null,
    end_ms: cut?.ends ? cut.to : null,
    fade_in_ms: cut?.in ?? 0,
    fade_out_ms: cut?.out ?? 0,
    voices: take.voices.map((v) => {
      const s = c.voices[v.performance_id] ?? DEFAULT_VOICE;
      return {
        performance_id: v.performance_id,
        gain: s.mute ? 0 : s.level * fromDb(v.gain_db),
        delay_ms: s.delay,
        fx: fxOf(s),
      };
    }),
  };
}
