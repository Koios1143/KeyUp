/**
 * QR code encoder: byte mode, error correction M, versions 1–10 (up to 213 bytes), per ISO/IEC
 * 18004. true in the result means dark.
 */
const EC = [10, 16, 26, 18, 24, 16, 18, 22, 22, 26];
/**
 * Per version: [number of blocks in group 1, data length per block, number of blocks in group 2];
 * group 2 blocks are each 1 longer.
 */
const BLOCKS = [
  [1, 16, 0],
  [1, 28, 0],
  [1, 44, 0],
  [2, 32, 0],
  [2, 43, 0],
  [4, 27, 0],
  [4, 31, 0],
  [2, 38, 2],
  [3, 36, 2],
  [4, 43, 1],
];
const ALIGN = [
  [],
  [6, 18],
  [6, 22],
  [6, 26],
  [6, 30],
  [6, 34],
  [6, 22, 38],
  [6, 24, 42],
  [6, 26, 46],
  [6, 28, 50],
];
const EXP = new Uint8Array(512),
  LOG = new Uint8Array(256);
for (let i = 0, x = 1; i < 255; i++) {
  EXP[i] = EXP[i + 255] = x;
  LOG[x] = i;
  x = (x << 1) ^ (x & 128 ? 0x11d : 0);
}
const mul = (a: number, b: number) => (a && b ? EXP[LOG[a] + LOG[b]] : 0);
function remainder(data: number[], n: number) {
  let g = [1];
  for (let i = 0; i < n; i++) {
    const next = new Array<number>(g.length + 1).fill(0);
    g.forEach((c, j) => {
      next[j] ^= c;
      next[j + 1] ^= mul(c, EXP[i]);
    });
    g = next;
  }
  const r = [...data, ...new Array<number>(n).fill(0)];
  for (let i = 0; i < data.length; i++) {
    const k = r[i];
    if (k) g.forEach((c, j) => (r[i + j] ^= mul(c, k)));
  }
  return r.slice(data.length);
}
const MASKS: ((r: number, c: number) => boolean)[] = [
  (r, c) => (r + c) % 2 === 0,
  (r) => r % 2 === 0,
  (_, c) => c % 3 === 0,
  (r, c) => (r + c) % 3 === 0,
  (r, c) => ((r >> 1) + ((c / 3) | 0)) % 2 === 0,
  (r, c) => ((r * c) % 2) + ((r * c) % 3) === 0,
  (r, c) => (((r * c) % 2) + ((r * c) % 3)) % 2 === 0,
  (r, c) => (((r + c) % 2) + ((r * c) % 3)) % 2 === 0,
];
const bch = (v: number, poly: number, bits: number) => {
  let d = v << bits;
  const top = 31 - Math.clz32(poly);
  for (let i = 31 - Math.clz32(d || 1); i >= top; i = d ? 31 - Math.clz32(d) : -1)
    d ^= poly << (i - top);
  return (v << bits) | d;
};
function penalty(m: boolean[][]) {
  const n = m.length;
  let p = 0,
    dark = 0;
  const line = (get: (i: number) => boolean) => {
    let run = 1,
      bits = get(0) ? 1 : 0;
    for (let i = 1; i < n; i++) {
      if (get(i) === get(i - 1)) {
        run++;
        if (run === 5) p += 3;
        else if (run > 5) p++;
      } else run = 1;
      bits = ((bits << 1) | (get(i) ? 1 : 0)) & 0x7ff;
      if (i >= 10 && (bits === 0x5d0 || bits === 0x05d)) p += 40;
    }
  };
  for (let i = 0; i < n; i++) {
    line((j) => m[i][j]);
    line((j) => m[j][i]);
    for (let j = 0; j < n; j++) {
      if (m[i][j]) dark++;
      if (
        i &&
        j &&
        m[i][j] === m[i - 1][j] &&
        m[i][j] === m[i][j - 1] &&
        m[i][j] === m[i - 1][j - 1]
      )
        p += 3;
    }
  }
  return p + Math.floor(Math.abs((dark * 20) / (n * n) - 10)) * 10;
}
export function qr(text: string): boolean[][] {
  const bytes = [...new TextEncoder().encode(text)],
    cap = BLOCKS.map(([a, k, b]) => a * k + b * (k + 1)),
    v = cap.findIndex((c, i) => bytes.length + (i >= 9 ? 3 : 2) <= c);
  if (v < 0) throw new RangeError('text is too long for QR version 10');
  const bits: number[] = [],
    put = (x: number, n: number) => {
      for (let i = n - 1; i >= 0; i--) bits.push((x >> i) & 1);
    };
  put(4, 4);
  put(bytes.length, v >= 9 ? 16 : 8);
  bytes.forEach((b) => put(b, 8));
  put(0, Math.min(4, cap[v] * 8 - bits.length));
  while (bits.length % 8) bits.push(0);
  const data: number[] = [];
  for (let i = 0; i < bits.length; i += 8) data.push(parseInt(bits.slice(i, i + 8).join(''), 2));
  for (let i = 0; data.length < cap[v]; i++) data.push(i % 2 ? 0x11 : 0xec);
  const [a, k, b] = BLOCKS[v],
    blocks: number[][] = [];
  for (let i = 0, o = 0; i < a + b; i++) {
    const len = i < a ? k : k + 1;
    blocks.push(data.slice(o, o + len));
    o += len;
  }
  const ecc = blocks.map((x) => remainder(x, EC[v])),
    stream: number[] = [];
  for (let i = 0; i <= k; i++) for (const x of blocks) if (i < x.length) stream.push(x[i]);
  for (let i = 0; i < EC[v]; i++) for (const x of ecc) stream.push(x[i]);
  const n = 17 + 4 * (v + 1),
    m = Array.from({ length: n }, () => new Array<boolean>(n).fill(false)),
    fixed = m.map((r) => r.map(() => false)),
    set = (r: number, c: number, on: boolean) => {
      if (r >= 0 && c >= 0 && r < n && c < n) {
        m[r][c] = on;
        fixed[r][c] = true;
      }
    };
  for (const [r, c] of [
    [3, 3],
    [3, n - 4],
    [n - 4, 3],
  ])
    for (let y = -4; y <= 4; y++)
      for (let x = -4; x <= 4; x++) {
        const d = Math.max(Math.abs(x), Math.abs(y));
        set(r + y, c + x, d !== 2 && d !== 4);
      }
  for (const r of ALIGN[v])
    for (const c of ALIGN[v])
      if (!fixed[r][c])
        for (let y = -2; y <= 2; y++)
          for (let x = -2; x <= 2; x++) set(r + y, c + x, Math.max(Math.abs(x), Math.abs(y)) !== 1);
  for (let i = 8; i < n - 8; i++) {
    if (!fixed[6][i]) set(6, i, i % 2 === 0);
    if (!fixed[i][6]) set(i, 6, i % 2 === 0);
  }
  if (v >= 6) {
    const w = bch(v + 1, 0x1f25, 12);
    for (let i = 0; i < 18; i++) {
      const on = ((w >> i) & 1) === 1,
        r = (i / 3) | 0,
        c = n - 11 + (i % 3);
      set(r, c, on);
      set(c, r, on);
    }
  }
  const format = (mask: number, grid: boolean[][]) => {
    const w = bch(mask, 0x537, 10) ^ 0x5412;
    for (let i = 0; i < 15; i++) {
      const on = ((w >> i) & 1) === 1;
      grid[i < 6 ? i : i < 8 ? i + 1 : n - 15 + i][8] = on;
      grid[8][i < 8 ? n - 1 - i : i === 8 ? 7 : 14 - i] = on;
    }
    grid[n - 8][8] = true;
  };
  for (let i = 0; i < 9; i++) {
    fixed[i][8] = fixed[8][i] = true;
    if (i < 8) fixed[n - 1 - i][8] = fixed[8][n - 1 - i] = true;
  }
  let at = 0;
  for (let c = n - 1; c > 0; c -= 2) {
    if (c === 6) c--;
    for (let i = 0; i < n; i++) {
      const r = ((c + 1) & 2) === 0 ? n - 1 - i : i;
      for (const x of [c, c - 1])
        if (!fixed[r][x]) {
          m[r][x] = (((stream[at >> 3] ?? 0) >> (7 - (at & 7))) & 1) === 1;
          at++;
        }
    }
  }
  let best: boolean[][] = m,
    low = Infinity;
  MASKS.forEach((f, i) => {
    const g = m.map((row, r) => row.map((x, c) => (fixed[r][c] ? x : x !== f(r, c))));
    format(i, g);
    const p = penalty(g);
    if (p < low) {
      low = p;
      best = g;
    }
  });
  return best;
}
/** SVG path with 1 unit per module, including a four-module quiet zone. */
export function qrPath(text: string): { size: number; d: string } {
  const m = qr(text);
  return {
    size: m.length + 8,
    d: m.flatMap((r, y) => r.map((on, x) => (on ? `M${x + 4} ${y + 4}h1v1h-1z` : ''))).join(''),
  };
}
