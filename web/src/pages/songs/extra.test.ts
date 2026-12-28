import { describe, expect, it } from 'vitest';
import type { Song } from '@/lib/api';
import type { DifficultyParts } from '@/lib/api/types/DifficultyParts';
import { difficulty } from '@/lib/songs/level';
import { isNew, reasons } from './extra';
const song = (o: object) =>
    ({
      difficulty: 5.44,
      readiness: { melody: true },
      quality: { melody: 0.9 },
      play_count: 0,
      added_at: 0,
      ...o,
    }) as unknown as Song,
  parts = (o: Partial<DifficultyParts>): DifficultyParts => ({
    estimated: false,
    range: 0,
    leaps: 0,
    speed: 0,
    runs: 0,
    long_notes: 0,
    ...o,
  });
describe('song row data', () => {
  it('names at most two clear reasons, the strongest first', () => {
    expect(reasons(parts({ range: 0.5, speed: 0.9, runs: 0.6 }))).toEqual(['speed', 'runs']);
    expect(reasons(parts({ leaps: 0.39 }))).toEqual([]);
    expect(reasons(null)).toEqual([]);
  });
  it('rounds a difficulty that is only an estimate', () => {
    expect(difficulty(song({}))).toEqual({ text: '5.4', estimated: false });
    expect(difficulty(song({ quality: { melody: 0.7 } }))).toEqual({ text: '5', estimated: true });
    expect(difficulty(song({ difficulty_parts: parts({ estimated: true }) }))?.estimated).toBe(
      true,
    );
    expect(difficulty(song({ difficulty: null }))).toBeNull();
  });
  it('marks a song as new for a week and only until it is sung', () => {
    expect(isNew(song({ added_at: 1e9 }), 1e9 + 6 * 864e5)).toBe(true);
    expect(isNew(song({ added_at: 1e9 }), 1e9 + 8 * 864e5)).toBe(false);
    expect(isNew(song({ added_at: 1e9, play_count: 1 }), 1e9)).toBe(false);
  });
});
