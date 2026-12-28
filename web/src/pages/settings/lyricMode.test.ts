import { beforeEach, expect, it, vi } from 'vitest';
import type { DownloadPlan, Lang, ModelInfo, PlanItem } from '@/lib/api';
import { lacking, modeOf, remember, remembered, SOURCES } from './lyricMode';

beforeEach(() => {
  const kept = new Map<string, string>();
  vi.stubGlobal('localStorage', {
    getItem: (k: string) => kept.get(k) ?? null,
    setItem: (k: string, v: string) => void kept.set(k, v),
  });
});
it('an empty list means listening', () => {
  expect(modeOf([])).toBe('listen');
  expect(modeOf(['qq'])).toBe('search');
});
it('restores the earlier selection, or every source', () => {
  expect(remembered()).toEqual([...SOURCES]);
  remember(['qq', 'lrclib']);
  remember([]);
  expect(remembered()).toEqual(['lrclib', 'qq']);
  localStorage.setItem('kara_lyric_sources', '["gone"]');
  expect(remembered()).toEqual([...SOURCES]);
  localStorage.setItem('kara_lyric_sources', '{');
  expect(remembered()).toEqual([...SOURCES]);
});
const plan = (languages: Lang[], ...items: [string[], PlanItem['state']][]) =>
  ({
    languages,
    items: items.map(([tasks, state], i) => ({ id: `m${i}`, tasks, state })),
  }) as unknown as DownloadPlan;
const have = (...tasks: string[]) => [{ id: 'x', tasks, state: 'ready' }] as unknown as ModelInfo[];
it('names the languages nothing installed can transcribe', () => {
  expect(
    lacking(
      plan(['zh', 'en'], [['asr.zh'], 'ready'], [['asr.en', 'align.en'], 'missing']),
      have('asr.zh'),
    ).langs,
  ).toEqual(['en']);
  expect(lacking(plan(['zh', 'en'], [['asr.en'], 'missing']), have('asr.en')).langs).toEqual([]);
  expect(lacking(plan(['zh', 'ja'], [['asr', 'align'], 'missing']), []).langs).toEqual([
    'zh',
    'ja',
  ]);
  expect(lacking(plan(['zh'], [['separation'], 'missing']), []).langs).toEqual([]);
});
it('tells when the download is running', () => {
  expect(lacking(plan(['zh'], [['asr.zh'], 'downloading']), []).coming).toBe(true);
  expect(
    lacking(plan(['zh', 'en'], [['asr.zh'], 'downloading'], [['asr.en'], 'missing']), []).coming,
  ).toBe(false);
});
