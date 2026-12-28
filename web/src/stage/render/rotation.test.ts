import { describe, expect, it } from 'vitest';
import {
  BRIGHT,
  due,
  glare,
  playable,
  RETRY_MS,
  Rotation,
  STUCK_MS,
  wants,
  type Artwork,
  type Rules,
} from './rotation';

const L = (s: string) => [...s].map((id) => ({ id }));
const seeded =
  (n = 7) =>
  () =>
    (n = (n * 16807) % 2147483647) / 2147483647;
const walk = (r: Rotation<{ id: string }>, n: number, now = 0) =>
  Array.from({ length: n }, () => {
    const x = r.peek(now);
    if (x) r.take(x.id);
    return x?.id ?? '-';
  }).join('');

describe('wants', () => {
  const a: Artwork = { backdrop: 'video', song: true, video: 'none', cover: false },
    r: Rules = { enabled: true, when: 'no_artwork' };
  it('only when the song has nothing to show', () => {
    expect(wants(a, r)).toBe(true);
    expect(wants({ ...a, cover: true }, r)).toBe(false);
    expect(wants({ ...a, video: 'ok' }, r)).toBe(false);
  });
  it('also when its own files cannot be loaded', () => {
    expect(wants({ ...a, video: 'bad' }, r)).toBe(true);
    expect(wants({ ...a, video: 'bad', cover: true }, r)).toBe(false);
  });
  it('no_video also replaces a lone cover', () => {
    const v: Rules = { ...r, when: 'no_video' };
    expect(wants({ ...a, cover: true }, v)).toBe(true);
    expect(wants({ ...a, video: 'ok', cover: true }, v)).toBe(false);
    expect(wants({ ...a, backdrop: 'cover', video: 'ok', cover: true }, v)).toBe(false);
  });
  it('respects the user and the host', () => {
    expect(wants({ ...a, backdrop: 'color' }, r)).toBe(false);
    expect(wants({ ...a, backdrop: 'black' }, r)).toBe(false);
    expect(wants(a, { ...r, enabled: false })).toBe(false);
    expect(wants({ ...a, song: false }, r)).toBe(false);
  });
});
describe('Rotation', () => {
  it('follows the list in order', () => {
    const r = new Rotation();
    r.set(L('abc'), false);
    expect(walk(r, 7)).toBe('abcabca');
  });
  it('peek does not use anything up', () => {
    const r = new Rotation(seeded());
    r.set(L('abcd'), true);
    const x = r.peek(0);
    expect(r.peek(0)).toBe(x);
  });
  it('shuffled: everything once per round, never twice in a row', () => {
    for (let s = 1; s < 40; s++) {
      const r = new Rotation(seeded(s));
      r.set(L('abcde'), true);
      const w = walk(r, 50);
      for (let i = 0; i < 50; i += 5) expect([...w.slice(i, i + 5)].sort().join('')).toBe('abcde');
      expect(w).not.toMatch(/(.)\1/);
    }
  });
  it('one item stays, none gives nothing', () => {
    const r = new Rotation();
    r.set(L('a'), true);
    expect(walk(r, 3)).toBe('a--');
    r.set([], true);
    expect(r.peek(0)).toBeNull();
  });
  it('the only item can come back after the background was switched off', () => {
    const r = new Rotation();
    r.set(L('a'), true);
    walk(r, 1);
    expect(r.peek(0, false)?.id).toBe('a');
    r.set(L('ab'), true);
    expect(r.peek(0, false)?.id).toBe('b');
    r.set(L('b'), true);
    r.take('b');
    r.fail('b', 0);
    expect(r.peek(0, false)).toBeNull();
  });
  it('skips broken files and tries them again later', () => {
    const r = new Rotation();
    r.set(L('abc'), false);
    r.fail('b', 0);
    expect(walk(r, 4)).toBe('acac');
    expect(walk(r, 3, RETRY_MS)).toBe('abc');
  });
  it('all broken: nothing, not an endless loop', () => {
    const r = new Rotation();
    r.set(L('ab'), true);
    r.fail('a', 0);
    r.fail('b', 0);
    expect(r.peek(1)).toBeNull();
  });
  it('a setting change keeps the place', () => {
    const r = new Rotation(seeded(3));
    r.set(L('abcde'), true);
    const seen = walk(r, 3);
    r.set(L('abcde'), true);
    expect([...(seen + walk(r, 2))].sort().join('')).toBe('abcde');
  });
  it('list changes in order mode continue from the same place', () => {
    const r = new Rotation();
    r.set(L('abcd'), false);
    walk(r, 2);
    r.set(L('acxd'), false);
    expect(walk(r, 3)).toBe('cxd');
    const q = new Rotation();
    q.set(L('abc'), false);
    walk(q, 1);
    q.set(L('zabc'), false);
    expect(walk(q, 1)).toBe('b');
  });
  it('a new item joins the current round', () => {
    const r = new Rotation(seeded(5));
    r.set(L('abc'), true);
    const w = walk(r, 1);
    r.set(L('abcd'), true);
    expect([...(w + walk(r, 3))].sort().join('')).toBe('abcd');
  });
  it('a deleted item is not shown again', () => {
    const r = new Rotation(seeded(9));
    r.set(L('abcd'), true);
    walk(r, 1);
    r.set(L('acd'), true);
    expect(r.has('b')).toBe(false);
    expect(walk(r, 12)).not.toContain('b');
  });
});
describe('due', () => {
  const p = {
    kind: 'image' as const,
    still: false,
    shownMs: 0,
    seconds: 20,
    ended: false,
    stuckMs: 0,
  };
  it('images by time', () => {
    expect(due({ ...p, shownMs: 19_900 })).toBe(false);
    expect(due({ ...p, shownMs: 20_000 })).toBe(true);
  });
  it('videos when finished, or when they do not move', () => {
    const v = { ...p, kind: 'video' as const, shownMs: 9e5 };
    expect(due(v)).toBe(false);
    expect(due({ ...v, ended: true })).toBe(true);
    expect(due({ ...v, stuckMs: STUCK_MS })).toBe(true);
    expect(due({ ...v, still: true })).toBe(true);
  });
});
describe('glare', () => {
  const px = (v: number) => Array.from({ length: 8 }, () => [v, v, v, 255]).flat();
  it('leaves dark pictures alone and brings white down to the limit', () => {
    expect(glare(px(60))).toBe(0);
    expect(glare(px(255))).toBeCloseTo(1 - BRIGHT);
    expect(glare([])).toBe(0);
  });
});
describe('playable', () => {
  const l = [
    { id: 'a', kind: 'image' as const },
    { id: 'v', kind: 'video' as const },
    { id: 'b', kind: 'image' as const },
  ];
  it('keeps everything while video is on', () => expect(playable(l, true)).toBe(l));
  it('leaves only images when the host turned video off', () => {
    expect(playable(l, false).map((x) => x.id)).toEqual(['a', 'b']);
    expect(playable([l[1]], false)).toEqual([]);
  });
  it('switching video off drops a video on screen and goes on with the images', () => {
    const r = new Rotation<(typeof l)[number]>();
    r.set(l, false);
    walk(r, 2);
    expect(r.current).toBe('v');
    r.set(playable(l, false), false);
    expect(r.has('v')).toBe(false);
    expect(walk(r, 3)).toBe('bab');
  });
});
