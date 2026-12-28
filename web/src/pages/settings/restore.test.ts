import { describe, expect, it } from 'vitest';
import type { BackupEffect } from '@/lib/api';
import { lines, suggest } from './restore';

const none: BackupEffect = {
  accounts_added: [],
  accounts_removed: [],
  accounts_updated: [],
  renamed: [],
  needs_pin: [],
  demoted: [],
  performances_added: 0,
  performances_removed: 0,
  playlists_added: 0,
  playlists_removed: 0,
  favorites_added: 0,
  favorites_removed: 0,
  missing_songs: 0,
};
describe('restore preview', () => {
  it('is empty when nothing changes', () => expect(lines(none)).toEqual([]));
  it('lists losses first and marks them', () => {
    const l = lines({
      ...none,
      accounts_added: ['甲'],
      accounts_removed: ['乙'],
      playlists_removed: 2,
      performances_added: 3,
    });
    expect(l.map((x) => x.bad)).toEqual([true, true, false, false]);
    expect(l[0].text).toContain('乙');
    expect(l[1].text).toContain('2');
    expect(l[1].text).not.toContain('0');
  });
  it('shortens long name lists', () => {
    const { text } = lines({ ...none, accounts_added: ['a', 'b', 'c', 'd', 'e', 'f', 'g'] })[0];
    expect(text).toContain('7');
    expect(text).not.toContain('g');
  });
  it('only suggests replacing when nothing here is lost', () => {
    expect(suggest(none)).toBe('replace');
    expect(suggest({ ...none, favorites_removed: 1 })).toBe('merge');
  });
});
