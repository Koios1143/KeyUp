import { describe, expect, it } from 'vitest';
import { THEMES } from '@/lib/state/prefs.svelte';
import { sideways, singerColors } from './colors';

describe('singer colours', () => {
  it('keep the theme for one singer', () => expect(singerColors(THEMES.mono.colors, 1).a).toBe('#ffffff'));
  it('never leave the first of several singers white', () => { const c = singerColors(THEMES.mono.colors, 2); expect(c.a).not.toBe('#ffffff'); expect(c.a).not.toBe(c.b); expect(c.all).toBe('#ffffff'); });
  it('keep a theme that has a colour already', () => expect(singerColors(THEMES.ice.colors, 2).a).toBe(THEMES.ice.colors[0]));
});
describe('dots of several singers', () => {
  it('step aside in opposite directions on the same note', () => { expect(sideways([50, 50], 0, 30)).toBe(-1); expect(sideways([50, 50], 1, 30)).toBe(1); });
  it('stay in place when apart or alone', () => { expect(sideways([50, 100], 0, 30)).toBe(0); expect(sideways([50, null], 0, 30)).toBe(0); expect(sideways([null, 50], 0, 30)).toBe(0); });
});
