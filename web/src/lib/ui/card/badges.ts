import type { Badge } from '@/lib/api/types';
import { t, type Key } from '@/lib/i18n';

/**
 * Shape indicates the kind: record = totals, hexagon = scoring, diamond = habits, shield = other.
 * When a number can explain the content, show the number directly.
 */
export type Shape = 'disc' | 'hex' | 'diamond' | 'shield';
export type Glyph =
  | 'mic'
  | 'clock'
  | 'wave'
  | 'hold'
  | 'dynamics'
  | 'metronome'
  | 'check'
  | 'chain'
  | 'vibrato'
  | 'up'
  | 'repeat'
  | 'duet'
  | 'globe'
  | 'import'
  | 'range'
  | 'star';
/** 48×48 paths, shared by the screen and share images. */
export const SHAPE: Record<Shape, string> = {
  disc: 'M24 3a21 21 0 1 1 0 42a21 21 0 1 1 0-42Z',
  hex: 'M21.6 3.6a5 5 0 0 1 4.8 0l13 7.5a5 5 0 0 1 2.4 4.2v17.4a5 5 0 0 1-2.4 4.2l-13 7.5a5 5 0 0 1-4.8 0l-13-7.5a5 5 0 0 1-2.4-4.2V15.3a5 5 0 0 1 2.4-4.2Z',
  diamond:
    'M24 2.6a5 5 0 0 1 3.5 1.5l16.4 16.4a5 5 0 0 1 0 7L27.5 43.9a5 5 0 0 1-7 0L4.1 27.5a5 5 0 0 1 0-7L20.5 4.1a5 5 0 0 1 3.5-1.5Z',
  shield:
    'M24 3.5h13a5 5 0 0 1 5 5v15.5c0 10-7.5 16.5-16 20.3a5 5 0 0 1-4 0C13.5 40.5 6 34 6 24V8.5a5 5 0 0 1 5-5Z',
};
export const GLYPH: Record<Glyph, string> = {
  mic: 'M24 13a4 4 0 0 1 4 4v6a4 4 0 0 1-8 0v-6a4 4 0 0 1 4-4ZM15.5 23a8.5 8.5 0 0 0 17 0M24 31.5V36',
  clock: 'M24 15v9l6 4',
  wave: 'M13 27c3-8 6-8 8-2s5 6 7-2 4-6 7-3',
  hold: 'M13 24h22M13 19v10M35 19v10',
  dynamics: 'M34 15 14 24l20 9',
  metronome: 'M19 14h10l4 20H15ZM24 28l7-12',
  check: 'M15 25l6 6 12-13',
  chain: 'M22 28l6-8M20 22l-3 3.5a5 5 0 0 0 7.5 6.5L26 30M28 26l3-3.5a5 5 0 0 0-7.5-6.5L22 18',
  vibrato: 'M12 24l3-6 4 12 4-12 4 12 4-12 4 12 1.5-6',
  up: 'M24 34V15M16 22.5 24 14.5l8 8',
  repeat: 'M15 24a9 9 0 0 1 15.5-6.2L33 20M33 14v6h-6M33 24a9 9 0 0 1-15.5 6.2L15 28M15 34v-6h6',
  duet: 'M19 16a4 4 0 1 1 0 8 4 4 0 0 1 0-8ZM12 33c0-4 3-6 7-6s7 2 7 6M29 16.5a4 4 0 0 1 0 7M31 27.3c3 .8 5 2.7 5 5.7',
  globe:
    'M24 13.5a10.5 10.5 0 1 1 0 21 10.5 10.5 0 0 1 0-21ZM13.5 24h21M24 13.5c6 6 6 15 0 21-6-6-6-15 0-21Z',
  import: 'M24 13v14M17.5 21l6.5 6.5 6.5-6.5M14 31v3.5h20V31',
  range: 'M24 12.5v23M19 17l5-5 5 5M19 31l5 5 5-5',
  star: 'M24 13l3.3 7 7.7 1-5.6 5.3 1.4 7.7-6.8-3.8-6.8 3.8 1.4-7.7L13 21l7.7-1Z',
};
type Look = { shape: Shape; glyph?: Glyph; text?: string };
const LOOK: Record<string, Look> = {
  first_song: { shape: 'disc', glyph: 'mic' },
  songs_10: { shape: 'disc', text: '10' },
  songs_50: { shape: 'disc', text: '50' },
  songs_200: { shape: 'disc', text: '200' },
  songs_1000: { shape: 'disc', text: '1000' },
  unique_25: { shape: 'disc', text: '25' },
  unique_100: { shape: 'disc', text: '100' },
  hours_10: { shape: 'disc', text: '10h' },
  hours_50: { shape: 'disc', text: '50h' },
  score_90: { shape: 'hex', text: '90' },
  score_95: { shape: 'hex', text: '95' },
  score_98: { shape: 'hex', glyph: 'star' },
  pitch_95: { shape: 'hex', glyph: 'wave' },
  stability_95: { shape: 'hex', glyph: 'hold' },
  expression_90: { shape: 'hex', glyph: 'dynamics' },
  rhythm_95: { shape: 'hex', glyph: 'metronome' },
  all_85: { shape: 'hex', text: '85' },
  no_miss: { shape: 'hex', glyph: 'check' },
  combo_50: { shape: 'hex', glyph: 'chain' },
  vibrato_20: { shape: 'hex', glyph: 'vibrato' },
  hard_85: { shape: 'hex', text: 'H' },
  level_8: { shape: 'hex', text: '8' },
  languages_3: { shape: 'shield', glyph: 'globe' },
  languages_5: { shape: 'shield', text: '5' },
  range_24: { shape: 'shield', glyph: 'range' },
  duet_1: { shape: 'shield', glyph: 'duet' },
  duet_20: { shape: 'shield', text: '20' },
  import_10: { shape: 'shield', glyph: 'import' },
  streak_7: { shape: 'diamond', text: '7' },
  streak_30: { shape: 'diamond', text: '30' },
  day_20: { shape: 'diamond', text: '20' },
  repeat_10: { shape: 'diamond', glyph: 'repeat' },
  improve_10: { shape: 'diamond', glyph: 'up' },
};
export const badgeLook = (id: string): Look => LOOK[id] ?? { shape: 'disc', glyph: 'star' };
const lookup = (id: string, field: 'name' | 'desc') => {
  const k = `profile.badge.${id}.${field}`,
    s = t(k as Key);
  return s === k ? null : s;
};
/**
 * Badges and titles share ids. The card has only ids, so names come from the dictionary; null if
 * not in it.
 */
export const badgeName = (id: string | null | undefined) => (id ? lookup(id, 'name') : null);
export const badgeText = (b: Badge) => ({
  name: lookup(b.id, 'name') ?? b.name,
  desc: lookup(b.id, 'desc') ?? b.description,
});
