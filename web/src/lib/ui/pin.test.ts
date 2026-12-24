import { expect, it } from 'vitest';
import { pinMin, pinOk } from './pin';

it('擁有者至少 6 位，其他人 4 位，只接受數字', () => {
  expect([pinMin('owner'), pinMin('member'), pinMin('guest'), pinMin(undefined)]).toEqual([6, 4, 4, 4]);
  expect(pinOk('12345', 6)).toBe(false); expect(pinOk('123456', 6)).toBe(true); expect(pinOk('1234', 4)).toBe(true); expect(pinOk('12ab', 4)).toBe(false); expect(pinOk('1'.repeat(33), 4)).toBe(false); expect(pinOk('', 4)).toBe(false);
});
