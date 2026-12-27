import { expect, test } from 'vitest';
import type { Profile } from '@/lib/api/types';
import { Keys, recordable, Take } from './take';

const who = (
  id: string | null,
  mic?: number,
  source: 'local' | 'remote' | 'none' = mic === undefined ? 'none' : 'local',
) => ({ source, mic, profile: id ? ({ id } as Profile) : null });
const set = (...x: string[]) => new Set(x),
  mics = (...a: Parameters<typeof recordable>) => recordable(...a).map((r) => r.mic);

test('同一支麥克風的每個人都同意才錄', () => {
  expect(mics([who('a', 0), who('b', 1)], set())).toEqual([]);
  expect(mics([who('a', 0), who('b', 1)], set('a'))).toEqual([0]);
  expect(mics([who('a', 0), who('b', 0)], set('a'))).toEqual([]);
  expect(recordable([who('b', 0), who('a', 0)], set('a', 'b'))).toEqual([{ mic: 0, key: 'a,b' }]);
  expect(mics([who('a', 0), who(null, 0)], set('a'))).toEqual([]);
  expect(mics([who('a', 0), who(null)], set('a'))).toEqual([]);
  expect(mics([who('a', 0), who('b', undefined, 'remote')], set('a'))).toEqual([0]);
});

const read = async (t: Take) => {
  const b = await t.wav()!.arrayBuffer(),
    h = new DataView(b);
  return {
    rate: h.getUint32(24, true),
    bytes: h.getUint32(40, true),
    size: b.byteLength,
    x: new Int16Array(b, 44),
  };
};
test('依播放時間排好，跳段不會錯開', async () => {
  const t = new Take('a', 1000),
    block = (v: number) => new Float32Array(10).fill(v);
  expect(t.wav()).toBeNull();
  t.push(0.5, block(0.5));
  t.push(0.51, block(0.25));
  t.push(2.1, block(1)); // Jump forward
  t.push(0.5, block(-2)); // Loop: overwrites the previous pass and truncates the excess.
  t.push(-0.005, block(0.1)); // Drop what comes before the start.
  const r = await read(t);
  expect([r.rate, r.bytes, r.size]).toEqual([1000, 2110 * 2, 2110 * 2 + 44]);
  expect([
    r.x[0],
    r.x[4],
    r.x[5],
    r.x[499],
    r.x[500],
    r.x[509],
    r.x[510],
    r.x[519],
    r.x[520],
    r.x[2100],
    r.x[2109],
  ]).toEqual([3277, 3277, 0, 0, -32767, -32767, 8192, 8192, 0, 32767, 32767]);
});
test('速度微調時接續前一段，不留空隙', async () => {
  const t = new Take('a', 48000);
  let at = 0;
  for (let i = 0; i < 200; i++) {
    t.push(at, new Float32Array(480).fill(0.5));
    at += (480 / 48000) * 1.005;
  }
  const { x } = await read(t);
  let holes = 0;
  for (let i = 1; i < x.length; i++) if (x[i] === 0 && x[i - 1] !== 0) holes++;
  expect(holes).toBe(0);
});
test('Key 依最後一次唱的為準', () => {
  const k = new Keys();
  expect(k.marks(2)).toEqual([{ at_ms: 0, key: 2 }]);
  for (let t = 500; t < 9000; t += 10) k.sung(t, t + 10, t < 5000 ? 0 : 3);
  expect(k.marks(0)).toEqual([
    { at_ms: 0, key: 0 },
    { at_ms: 5000, key: 3 },
  ]);
  for (let t = 2000; t < 3000; t += 10) k.sung(t, t + 10, -1);
  expect(k.marks(0)).toEqual([
    { at_ms: 0, key: 0 },
    { at_ms: 2000, key: -1 },
    { at_ms: 3000, key: 0 },
    { at_ms: 5000, key: 3 },
  ]);
});
test('小聲的不算有人在唱', () => {
  const t = new Take('a', 1000);
  t.push(0, new Float32Array(1000).fill(0.001));
  expect(t.heard).toBe(0);
  t.push(1, new Float32Array(500).fill(0.1));
  expect(t.heard).toBe(0.5);
});
