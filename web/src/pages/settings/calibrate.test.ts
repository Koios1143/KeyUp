import { expect, test } from 'vitest';
import { chirp, findDelay } from './calibrate';

const sr = 16000,
  starts = [1600, 12800, 24000, 35200, 46400];
function record(delayMs: number, gain: number, noise: number) {
  const ref = chirp(sr),
    rec = new Float32Array(sr * 4);
  let s = 7;
  const r = () => ((s = (s * 16807) % 2147483647) / 2147483647 - 0.5) * 2 * noise;
  for (let i = 0; i < rec.length; i++) rec[i] = r();
  for (const at of starts)
    ref.forEach((x, i) => {
      const o = at + Math.round((delayMs * sr) / 1000) + i;
      if (o < rec.length) rec[o] += x * gain;
    });
  return findDelay(ref, rec, starts, sr);
}
test('有雜音時仍量得到延遲', () => {
  const r = record(87, 0.3, 0.05);
  expect(Math.abs(r.round_trip_ms - 87)).toBeLessThan(1);
  expect(r.confidence).toBeGreaterThan(0.8);
});
test('沒收到測試音時信心低', () => {
  expect(record(0, 0, 0.05).confidence).toBeLessThan(0.5);
  expect(record(0, 0, 0).confidence).toBeLessThan(0.5);
});
