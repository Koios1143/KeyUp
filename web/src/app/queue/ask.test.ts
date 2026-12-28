import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { prefs } from '@/lib/state/prefs.svelte';
import { askAdd } from './ask.svelte';

vi.mock('@/pages/import/allowed', () => ({
  tooLong: (ms?: number) => (ms && ms > 300_000 ? 'long' : null),
}));
vi.stubGlobal(
  'CSSStyleSheet',
  class {
    replaceSync() {}
  },
);
vi.stubGlobal('document', {
  adoptedStyleSheets: [],
  documentElement: { style: { setProperty() {} }, classList: { toggle() {} } },
});
const song = { id: 's1', title: '歌' };
beforeEach(() => {
  prefs.ui.confirm_first = true;
});
afterEach(() => askAdd.no());
test('a tap only asks; the song is added on yes', () => {
  const run = vi.fn();
  askAdd.want(song, { next: true }, run);
  expect(run).not.toHaveBeenCalled();
  expect(askAdd.now?.next).toBe(true);
  askAdd.no();
  askAdd.yes(false);
  expect(run).not.toHaveBeenCalled();
  askAdd.want(song, {}, run);
  askAdd.yes(false);
  askAdd.yes(false);
  expect(run).toHaveBeenCalledOnce();
  expect(prefs.ui.confirm_first).toBe(true);
});
test('the key can still be changed while asking', () => {
  const run = vi.fn();
  askAdd.want(song, { key: 1 }, run);
  askAdd.yes(false, { key: -2 });
  expect(run).toHaveBeenCalledWith({ key: -2 });
});
test('a song over the length limit is refused before anything is asked', () => {
  const run = vi.fn();
  askAdd.want({ ...song, duration_ms: 490_000 }, {}, run);
  expect(askAdd.now).toBeNull();
  prefs.ui.confirm_first = false;
  askAdd.want({ ...song, duration_ms: 490_000 }, {}, run);
  expect(run).not.toHaveBeenCalled();
});
test('asking can be turned off right there, and resetting the look keeps that', () => {
  const run = vi.fn();
  askAdd.want(song, {}, run);
  askAdd.yes(true);
  expect(prefs.ui.confirm_first).toBe(false);
  prefs.reset();
  askAdd.want(song, {}, run);
  expect(run).toHaveBeenCalledTimes(2);
  expect(askAdd.now).toBeNull();
});
test('holding a key adds the song once, also without asking', () => {
  const run = vi.fn();
  prefs.ui.confirm_first = false;
  const held = { id: 's2', title: '歌' };
  for (let i = 0; i < 31; i++) askAdd.want(held, {}, run);
  expect(run).toHaveBeenCalledOnce();
  askAdd.want({ id: 's3', title: '歌' }, {}, run);
  expect(run).toHaveBeenCalledTimes(2);
});
test('songs are added without asking unless it was turned on', () => {
  prefs.replace({ theme: {}, pitch: {}, lyrics: {}, stage: {} } as never);
  expect(prefs.ui.confirm_first).toBe(false);
  const run = vi.fn();
  askAdd.want({ id: 's9', title: '歌' }, {}, run);
  expect(run).toHaveBeenCalledOnce();
});
