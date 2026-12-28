/**
 * The same interface as PitchDetector in kara-wasm. This TypeScript version is used when WASM fails
 * to load; it can only draw the line, not score.
 */
export interface Detector {
  push(mono: Float32Array): number;
  tMs(i: number): number;
  midi(i: number): number;
  confidence(i: number): number;
  rmsDb(i: number): number;
  reset(): void;
  free?(): void;
  /**
   * When hearing several people, look for these pitches first. Only the WASM version supports this.
   */
  setExpected?(midi: Float32Array): void;
}
type Frame = { t: number; midi: number; conf: number; db: number };
const HOP_MS = 10,
  ON = 0.78,
  OFF = 0.62;

/** McLeod pitch method: downsample to about 16 kHz, then compute normalized autocorrelation. */
export class NsdfDetector implements Detector {
  private readonly decim: number;
  private readonly fs: number;
  private readonly fir: Float32Array;
  private readonly line: Float32Array;
  private lp = 0;
  private phase = 0;
  private readonly win: number;
  private readonly lo: number;
  private readonly hi: number;
  private readonly buf: Float32Array;
  private readonly x: Float32Array;
  private readonly d: Float32Array;
  private n = 0;
  private next: number;
  private out: Frame[] = [];
  private voiced = false;
  private hpX = 0;
  private hpY = 0;
  constructor(private readonly sr: number) {
    this.decim = Math.max(1, Math.round(sr / 16000));
    this.fs = sr / this.decim;
    const taps = 8 * this.decim * 2 + 1,
      mid = taps >> 1,
      fc = Math.min(0.45, 4500 / sr);
    let sum = 0;
    this.fir = Float32Array.from({ length: taps }, (_, i) => {
      const k = i - mid,
        w = 0.5 + 0.5 * Math.cos((Math.PI * k) / (mid + 1)),
        v = (k ? Math.sin(2 * Math.PI * fc * k) / (Math.PI * k) : 2 * fc) * w;
      sum += v;
      return v;
    }).map((v) => v / sum);
    this.line = new Float32Array(taps);
    this.win = Math.round(this.fs * 0.04);
    this.lo = Math.floor(this.fs / 1100);
    this.hi = Math.ceil(this.fs / 65);
    this.buf = new Float32Array(8192);
    this.x = new Float32Array(this.win);
    this.d = new Float32Array(this.hi + 2);
    this.next = this.win;
  }
  reset() {
    this.line.fill(0);
    this.buf.fill(0);
    this.n = 0;
    this.phase = 0;
    this.next = this.win;
    this.out = [];
    this.voiced = false;
    this.hpX = this.hpY = 0;
  }
  push(mono: Float32Array): number {
    this.out = [];
    const { fir, line } = this,
      taps = fir.length;
    for (const s of mono) {
      line[this.lp] = Number.isFinite(s) ? s : 0;
      this.lp = (this.lp + 1) % taps;
      if (++this.phase < this.decim) continue;
      this.phase = 0;
      let y = 0;
      for (let k = 0, p = this.lp; k < taps; k++) {
        y += line[p] * fir[k];
        if (++p === taps) p = 0;
      }
      const hp = y - this.hpX + 0.985 * this.hpY;
      this.hpX = y;
      this.hpY = hp;
      this.buf[this.n++ & 8191] = hp;
      if (this.n >= this.next) {
        this.next += (this.fs * HOP_MS) / 1000;
        this.out.push(this.analyse());
      }
    }
    return this.out.length;
  }
  private analyse(): Frame {
    const { win: N, x, d, lo, hi } = this;
    let e = 0;
    for (let i = 0; i < N; i++) {
      const v = this.buf[(this.n - N + i) & 8191];
      x[i] = v;
      e += v * v;
    }
    const db = 10 * Math.log10(e / N + 1e-12),
      t = (((this.n - N / 2) * this.decim - this.fir.length / 2) / this.sr) * 1000,
      none = (): Frame => {
        this.voiced = false;
        return { t, midi: NaN, conf: 0, db };
      };
    if (db < (this.voiced ? -61 : -58)) return none();
    let m = 2 * e,
      max = 0;
    for (let l = 0; l <= hi + 1; l++) {
      let ac = 0;
      for (let i = 0; i < N - l; i++) ac += x[i] * x[i + l];
      if (l >= lo - 1) {
        d[l] = (2 * ac) / (m || 1);
        if (l > lo && d[l] > max && d[l] > d[l - 1]) max = d[l];
      }
      m -= x[N - 1 - l] ** 2 + x[l] ** 2;
    }
    if (max < (this.voiced ? OFF : ON)) return none();
    for (let l = lo; l <= hi; l++)
      if (d[l] > max * 0.9 && d[l] >= d[l - 1] && d[l] >= d[l + 1]) {
        const c = d[l - 1] - 2 * d[l] + d[l + 1],
          p = c ? (0.5 * (d[l - 1] - d[l + 1])) / c : 0;
        this.voiced = true;
        return {
          t,
          midi: 69 + 12 * Math.log2(this.fs / (l + p) / 440),
          conf: Math.min(1, d[l]),
          db,
        };
      }
    return none();
  }
  tMs(i: number) {
    return this.out[i]?.t ?? NaN;
  }
  midi(i: number) {
    return this.out[i]?.midi ?? NaN;
  }
  confidence(i: number) {
    return this.out[i]?.conf ?? 0;
  }
  rmsDb(i: number) {
    return this.out[i]?.db ?? -120;
  }
}
