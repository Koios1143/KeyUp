import { expect, it } from 'vitest';
import { pinOk } from './pin';

it('新的 PIN 是 6 到 32 位數字', () => {
  for (const p of ['123456', '1'.repeat(32)]) expect(pinOk(p)).toBe(true);
  for (const p of ['', '1234', '12345', '12345a', '1'.repeat(33)]) expect(pinOk(p)).toBe(false);
});
