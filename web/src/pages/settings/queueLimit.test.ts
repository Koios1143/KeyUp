import { expect, test } from 'vitest';
import { limitFrom, limitOptions, limitValue } from './queueLimit';
import { find } from './sections';

test('待唱上限的三種狀態可以來回轉換', () => {
  for (const [v, s] of [
    [null, 'rule'],
    [0, '0'],
    [5, '5'],
  ] as const) {
    expect(limitValue({ queue_limit: v ?? undefined })).toBe(s);
    expect(limitFrom(s)).toBe(v);
  }
  expect(limitValue({})).toBe('rule');
});
test('選單寫出一般設定目前的上限，也包含選單以外的數字', () => {
  expect(limitOptions(3, 'rule')[0].label).toContain('3 首');
  expect(limitOptions(null, 'rule')[0].label).toContain('不限');
  expect(limitOptions(3, '40').at(-1)!.value).toBe('40');
  expect(limitOptions(3, '5')).toHaveLength(22);
});
test('舊名稱仍找得到點歌順序', () => {
  for (const q of ['公平排隊', 'round robin', '輪流', '點歌順序'])
    expect(find(q, true)[0]?.id).toBe('fair_queue');
  expect(find('公平排隊', true)).toHaveLength(1);
  expect(find('待唱上限', true).map((x) => x.id)).toContain('users');
});
