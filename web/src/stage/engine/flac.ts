/** 找 FLAC 音框邊界，讓一首歌能分段解碼：不必一次把整軌展開成 100 MB 以上的浮點數，也能邊下載邊開始播。 */
export type FlacInfo = {
  head: Uint8Array;
  start: number;
  rate: number;
  channels: number;
  total: number;
};
const CRC8 = new Uint8Array(256).map((_, i) => {
  let c = i;
  for (let k = 0; k < 8; k++) c = c & 0x80 ? ((c << 1) ^ 0x07) & 0xff : (c << 1) & 0xff;
  return c;
});

/** 讀檔頭。資料還不夠時回傳 'more'，不是 FLAC 回傳 null。 */
export function flacInfo(b: Uint8Array): FlacInfo | 'more' | null {
  if (b.length < 42) return 'more';
  if (b[0] !== 0x66 || b[1] !== 0x4c || b[2] !== 0x61 || b[3] !== 0x43 || (b[4] & 0x7f) !== 0)
    return null;
  let p = 4;
  for (;;) {
    if (b.length < p + 4) return 'more';
    const last = b[p] & 0x80,
      n = (b[p + 1] << 16) | (b[p + 2] << 8) | b[p + 3];
    p += 4 + n;
    if (last) break;
  }
  const s = 8,
    rate = (b[s + 10] << 12) | (b[s + 11] << 4) | (b[s + 12] >> 4),
    channels = ((b[s + 12] >> 1) & 7) + 1;
  const total =
    (b[s + 13] & 0x0f) * 2 ** 32 +
    ((b[s + 14] << 24) >>> 0) +
    (b[s + 15] << 16) +
    (b[s + 16] << 8) +
    b[s + 17];
  // 只留 STREAMINFO；總長度與 MD5 清空，因為每段都不是完整的檔案
  const head = new Uint8Array(42);
  head.set(b.subarray(0, 42));
  head[4] = 0x80;
  head[s + 13] &= 0xf0;
  head.fill(0, s + 14, s + 34);
  return { head, start: p, rate, channels, total };
}
/** 位置 i 是合法音框時回傳它的第一個取樣編號，否則 −1。 */
export function flacFrame(b: Uint8Array, i: number, channels: number): number {
  if (b[i] !== 0xff || (b[i + 1] & 0xfe) !== 0xf8 || i + 16 > b.length) return -1;
  const bs = b[i + 2] >> 4,
    sr = b[i + 2] & 15,
    ch = b[i + 3] >> 4,
    ss = (b[i + 3] >> 1) & 7;
  if (!bs || sr === 15 || ch > 10 || ss === 3 || b[i + 3] & 1 || (ch < 8 ? ch + 1 : 2) !== channels)
    return -1;
  let p = i + 4;
  const c = b[p];
  let n =
    c < 0x80
      ? 0
      : c < 0xc0
        ? -1
        : c < 0xe0
          ? 1
          : c < 0xf0
            ? 2
            : c < 0xf8
              ? 3
              : c < 0xfc
                ? 4
                : c < 0xfe
                  ? 5
                  : c === 0xfe
                    ? 6
                    : -1;
  if (n < 0) return -1;
  let num = n ? c & (0x3f >> n) : c;
  p++;
  while (n-- > 0) {
    if ((b[p] & 0xc0) !== 0x80) return -1;
    num = num * 64 + (b[p++] & 0x3f);
  }
  let size = bs === 1 ? 192 : bs < 6 ? 576 << (bs - 2) : 256 << (bs - 8);
  if (bs === 6) size = b[p++] + 1;
  else if (bs === 7) {
    size = ((b[p] << 8) | b[p + 1]) + 1;
    p += 2;
  }
  if (sr === 12) p += 1;
  else if (sr > 12) p += 2;
  let crc = 0;
  for (let k = i; k < p; k++) crc = CRC8[crc ^ b[k]];
  if (crc !== b[p]) return -1;
  return b[i + 1] & 1 ? num : num * size;
}
/** 從尾端往回找最後一個音框起點。`min` 為這段已知的下限取樣編號，用來排除碰巧符合的位元組。 */
export function lastFrame(
  b: Uint8Array,
  from: number,
  channels: number,
  min: number,
): { at: number; sample: number } | null {
  for (let i = b.length - 16; i > from; i--) {
    if (b[i] !== 0xff) continue;
    const s = flacFrame(b, i, channels);
    if (s > min && s < min + 48000 * 120) return { at: i, sample: s };
  }
  return null;
}
export const concat = (a: Uint8Array, b: Uint8Array) => {
  const o = new Uint8Array(a.length + b.length);
  o.set(a);
  o.set(b, a.length);
  return o;
};
