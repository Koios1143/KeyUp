import { expect, it } from 'vitest';
import type { Line } from '@/lib/api/types';
import { READING_LANGS, readings, rubyLangs } from './reading';

const line = (...t: [string, string | null][]) =>
  ({ tokens: t.map(([text, ruby]) => ({ text, ruby })) }) as unknown as Line;
const zh = line(['音', 'yīn'], ['樂', 'yuè']),
  ja = line(['夜', 'よる'], ['の', null]),
  yue = line(['我', 'ngo5']);
it('shows zhuyin or pinyin for Chinese only when readings are on for it', () => {
  expect(readings(zh, 'zh', { ruby: [...READING_LANGS], chinese_reading: 'zhuyin' })).toEqual([
    'ㄧㄣ',
    'ㄩㄝˋ',
  ]);
  expect(readings(zh, 'zh', { ruby: [...READING_LANGS], chinese_reading: 'pinyin' })).toEqual([
    'yīn',
    'yuè',
  ]);
  expect(readings(zh, 'zh', { ruby: ['ja'], chinese_reading: 'zhuyin' })).toEqual([null, null]);
});
it('leaves the other languages alone', () => {
  expect(readings(ja, 'zh', { ruby: ['ja'], chinese_reading: 'zhuyin' })).toEqual(['よる', null]);
  expect(readings(ja, 'ja', { ruby: [], chinese_reading: 'zhuyin' })).toEqual([null, null]);
  expect(readings(yue, 'yue', { ruby: [...READING_LANGS], chinese_reading: 'zhuyin' })).toEqual([
    'ngo5',
  ]);
});
it('puts the romanization above Korean, which has no other reading', () => {
  const ko = { tokens: [{ text: '첫', ruby: null, roman: 'cheot' }] } as unknown as Line;
  expect(readings(ko, 'ko', { ruby: ['ko'], chinese_reading: 'pinyin' })).toEqual(['cheot']);
  expect(readings(ko, 'ko', { ruby: ['ja'], chinese_reading: 'pinyin' })).toEqual([null]);
});
it('reads the settings of older versions', () => {
  expect(['off', 'auto', 'always', ['ko', 'en', 'zh'], 3].map(rubyLangs)).toEqual([
    [],
    ['ja'],
    ['ja', 'zh', 'yue', 'nan', 'ko'],
    ['zh', 'ko'],
    null,
  ]);
});
