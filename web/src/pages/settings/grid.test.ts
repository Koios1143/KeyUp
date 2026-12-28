import { expect, test } from 'vitest';
import { moved, shown, step, target } from './grid';

const c = { cols: 3, w: 100, h: 80 };
test('拖曳到最近的格子，並限制在清單內', () => {
  expect(target(0, 0, 0, 8, c)).toBe(0);
  expect(target(0, 130, 0, 8, c)).toBe(1);
  expect(target(1, -20, 90, 8, c)).toBe(4);
  expect(target(2, 500, 0, 8, c)).toBe(2);
  expect(target(2, 0, 900, 8, c)).toBe(7);
  expect(target(4, -900, -900, 8, c)).toBe(0);
});
test('其他格子讓出位置，結果與放開後的順序相同', () => {
  const list = ['a', 'b', 'c', 'd', 'e'];
  for (const [from, to] of [
    [0, 3],
    [4, 1],
    [2, 2],
  ]) {
    const seen: string[] = [];
    list.forEach((x, i) => (seen[shown(i, from, to)] = x));
    expect(seen).toEqual(moved(list, from, to));
  }
});
test('方向鍵', () => {
  expect(step('ArrowRight', 0, 8, 3)).toBe(1);
  expect(step('ArrowLeft', 0, 8, 3)).toBe(0);
  expect(step('ArrowRight', 7, 8, 3)).toBe(7);
  expect(step('ArrowDown', 1, 8, 3)).toBe(4);
  expect(step('ArrowDown', 5, 8, 3)).toBe(7);
  expect(step('ArrowDown', 7, 8, 3)).toBe(7);
  expect(step('ArrowUp', 1, 8, 3)).toBe(1);
  expect(step('Home', 5, 8, 3)).toBe(0);
  expect(step('End', 5, 8, 3)).toBe(7);
  expect(step('Tab', 5, 8, 3)).toBe(5);
});
