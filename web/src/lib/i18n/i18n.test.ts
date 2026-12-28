import { describe, expect, it } from 'vitest';
import en from './en';
import ja from './ja';
import { guess, words } from './state.svelte';
import { t } from './index';
import hans from './zh-Hans';
import zh from './zh-Hant';

type D = { [k: string]: string | D };
const flat = (d: D, p = ''): [string, string][] =>
  Object.entries(d).flatMap(([k, v]) =>
    typeof v === 'string' ? [[p + k, v] as [string, string]] : flat(v, `${p}${k}.`),
  );
const holes = (s: string) =>
  [...new Set([...s.matchAll(/\{(\w+)(\|[^}]*)?\}/g)].map((m) => m[1]))].sort().join();
const base = flat(zh);

describe.each([
  ['zh-Hans', hans],
  ['en', en],
  ['ja', ja],
] as [string, D][])('%s', (id, d) => {
  const all = new Map(flat(d));
  it('has the same keys', () =>
    expect([...all.keys()].sort()).toEqual(base.map(([k]) => k).sort()));
  it('uses the same parameters', () =>
    expect(base.filter(([k, v]) => holes(v) !== holes(all.get(k) ?? '')).map(([k]) => k)).toEqual(
      [],
    ));
  it('keeps the same number of lines', () =>
    expect(
      base
        .filter(([k, v]) => v.split('\n').length !== all.get(k)?.split('\n').length)
        .map(([k]) => k),
    ).toEqual([]));
  it('is not left empty', () =>
    expect(base.filter(([k, v]) => v && !all.get(k)?.trim()).map(([k]) => k)).toEqual([]));
  if (id === 'en')
    it('has no Chinese left', () =>
      expect([...all].filter(([, v]) => /[\u4e00-\u9fff]/.test(v)).map(([k]) => k)).toEqual([]));
});
it('picks the first language the device knows', () => {
  expect(guess(['zh-CN'])).toBe('zh-Hans');
  expect(guess(['zh-Hant-HK', 'en'])).toBe('zh-Hant');
  expect(guess(['zh-TW'])).toBe('zh-Hant');
  expect(guess(['fr-FR', 'ja-JP'])).toBe('ja');
  expect(guess(['ko-KR'])).toBe('en');
  expect(guess([])).toBe('en');
});
it('changes language and writes plurals', async () => {
  await words.use('en');
  expect(t('common.settings')).toBe('Settings');
  words.dict = { common: { songs_count: '{n} {n|song|songs}' } };
  expect(t('common.songs_count', { n: 1 })).toBe('1 song');
  expect(t('common.songs_count', { n: '1,200' })).toBe('1,200 songs');
  expect(t('common.save')).toBe('儲存');
  words.id = 'zh-Hant';
  words.dict = zh;
});
