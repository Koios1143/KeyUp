import { describe, expect, it } from 'vitest';
import { MAX_SIDE, shrink } from './backdrop.svelte';

describe('own background', () => {
  it('is scaled down to the longest side and never up', () => {
    expect(shrink(8000, 6000)).toEqual([MAX_SIDE, 1920]);
    expect(shrink(3000, 12_000)).toEqual([640, MAX_SIDE]);
    expect(shrink(800, 600)).toEqual([800, 600]);
    expect(shrink(60_000, 3)).toEqual([MAX_SIDE, 1]);
  });
});
