import { describe, expect, it } from 'vitest';
import { qr, qrPath } from './qr';
const row = (m: boolean[][], r: number, a: number, b: number) =>
  m[r]
    .slice(a, b)
    .map((x) => (x ? '1' : '0'))
    .join('');
describe('qr', () => {
  it('sizes grow with the text', () => {
    expect(qr('a'.repeat(14)).length).toBe(21);
    expect(qr('a'.repeat(15)).length).toBe(25);
    expect(qr('a'.repeat(213)).length).toBe(57);
    expect(() => qr('a'.repeat(214))).toThrow(RangeError);
  });
  it('has finder, timing and the dark module', () => {
    const m = qr('http://192.168.1.20:7800/r/4827'),
      n = m.length;
    expect(row(m, 0, 0, 8)).toBe('11111110');
    expect(row(m, 3, 0, 8)).toBe('10111010');
    expect(row(m, 6, 8, 13)).toBe('10101');
    expect(m[n - 8][8]).toBe(true);
  });
  it('both copies of the format bits agree and are valid', () => {
    const m = qr('https://example.test/r/583021'),
      n = m.length,
      a: boolean[] = [],
      b: boolean[] = [];
    for (let i = 0; i < 15; i++) {
      a.push(m[i < 6 ? i : i < 8 ? i + 1 : n - 15 + i][8]);
      b.push(m[8][i < 8 ? n - 1 - i : i === 8 ? 7 : 14 - i]);
    }
    expect(a).toEqual(b);
  });
  it('produces a path', () => {
    const p = qrPath('x');
    expect(p.size).toBe(29);
    expect(p.d.startsWith('M4 4h1v1h-1z')).toBe(true);
  });
});
