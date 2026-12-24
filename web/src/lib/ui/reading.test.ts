import { expect, it } from 'vitest';
import type { Line } from '@/lib/api/types';
import { readings } from './reading';

const line = (...t: [string, string | null][]) => ({ tokens: t.map(([text, ruby]) => ({ text, ruby })) }) as unknown as Line;
const zh = line(['音', 'yīn'], ['樂', 'yuè']), ja = line(['夜', 'よる'], ['の', null]), yue = line(['我', 'ngo5']);
it('shows zhuyin or pinyin for Chinese only when readings are on for every language', () => {
  expect(readings(zh, 'zh', { ruby: 'always', chinese_reading: 'zhuyin' })).toEqual(['ㄧㄣ', 'ㄩㄝˋ']); expect(readings(zh, 'zh', { ruby: 'always', chinese_reading: 'pinyin' })).toEqual(['yīn', 'yuè']);
  expect(readings(zh, 'zh', { ruby: 'auto', chinese_reading: 'zhuyin' })).toEqual([null, null]);
});
it('leaves the other languages alone', () => {
  expect(readings(ja, 'zh', { ruby: 'auto', chinese_reading: 'zhuyin' })).toEqual(['よる', null]); expect(readings(ja, 'ja', { ruby: 'off', chinese_reading: 'zhuyin' })).toEqual([null, null]); expect(readings(yue, 'yue', { ruby: 'always', chinese_reading: 'zhuyin' })).toEqual(['ngo5']);
});
