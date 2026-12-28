import { describe, expect, it } from 'vitest';
import { MARKS, markOf, saidOf } from './duet';

describe('whether a song is a duet', () => {
  it('goes back and forth between the choice and what is stored', () => {
    for (const m of MARKS) expect(markOf(saidOf(m))).toBe(m);
    expect(markOf(undefined)).toBe('auto');
  });
});
