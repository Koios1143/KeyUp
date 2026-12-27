import { expect, test } from 'vitest';
import type { DownloadPlan, PlanItem } from '@/lib/api';
import { action, added, noncommercial, purpose, removable, toGet, unlicensed } from './downloads';

const item = (id: string, state: PlanItem['state'], x: Partial<PlanItem> = {}): PlanItem => ({
  id,
  kind: 'model',
  name: id,
  tasks: [],
  languages: [],
  bytes: 1,
  approximate: false,
  license: 'MIT',
  commercial_use: true,
  homepage: '',
  state,
  progress: 0,
  ...x,
});
test('增加語言只列多出來而且還沒安裝的項目', () => {
  const now = [item('a', 'ready'), item('b', 'missing')],
    next = [...now, item('c', 'missing'), item('d', 'ready'), item('e', 'downloading')];
  expect(added(next, now).map((i) => i.id)).toEqual(['c']);
  expect(toGet(next).map((i) => i.id)).toEqual(['b', 'c']);
});
test('移除語言只提供原本需要、現在用不到的已安裝模型', () => {
  const plan = { unused: ['old', 'c'] } as unknown as DownloadPlan;
  expect(removable(plan, [item('a', 'ready'), item('c', 'ready')]).map((i) => i.id)).toEqual(['c']);
});
test('用途合併相同種類的工作', () => {
  expect(purpose(item('x', 'missing', { tasks: ['align.zh', 'asr.zh', 'asr.ja', 'lid'] }))).toBe(
    '辨識歌詞、語言判斷、逐字對時',
  );
  expect(purpose(item('js-runtime', 'missing', { kind: 'tool' }))).toBe('讀取 YouTube 影片時需要');
});
test('按鈕以模型數量為準', () => {
  const tool = item('uv', 'missing', { kind: 'tool' });
  expect(action([item('a', 'missing'), tool])).toBe('下載 1 個模型');
  expect(action([tool])).toBe('下載 1 項工具');
});
test('只有明文禁止的授權才算不可商用，沒寫授權的另外提醒', () => {
  const x = (license: string, commercial_use: boolean) => {
    const i = item('a', 'ready', { license, commercial_use });
    return [noncommercial(i), unlicensed(i)];
  };
  expect(x('CC-BY-NC-4.0', false)).toEqual([true, false]);
  expect(x('unspecified', false)).toEqual([false, true]);
  expect(x('GPL-3.0', true)).toEqual([false, false]);
});
