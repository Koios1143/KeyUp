import { expect, test } from 'vitest';
import { apply, changes, inverse } from './patch';

const s = { a: { x: 1, y: 'k', list: [1, 2] }, b: true, o: {} as Record<string, string> };
test('套用後再套用反向會回到原值', () => {
  const p = { a: { x: 2, list: [3] }, o: { t: 'm' } },
    next = apply(s, p);
  expect(next).toEqual({ a: { x: 2, y: 'k', list: [3] }, b: true, o: { t: 'm' } });
  expect(apply(next, inverse(s, p))).toEqual(s);
  expect(s.a.x).toBe(1);
});
test('null 會移除欄位', () =>
  expect(apply({ a: 1, b: 2 } as { a: number; b?: number }, { b: null })).toEqual({ a: 1 }));
test('列出實際會改變的欄位', () =>
  expect(changes(s, { a: { x: 1, y: 'z' }, b: false })).toEqual(['a.y', 'b']));
