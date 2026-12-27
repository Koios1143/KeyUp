/** 與主機 `/api/v1/mic` 的封包格式與時鐘換算。見 docs/CONTRACTS.md。 */
export const HEADER = 24;
/** 小端：u16 版本、u16 樣本數、u32 取樣率、f64 第一個樣本的編號、f64 收音時間（主機毫秒，未知為 NaN）、i16 樣本。 */
export function pack(
  x: Float32Array,
  rate: number,
  index: number,
  atMs: number | null,
): ArrayBuffer {
  const b = new ArrayBuffer(HEADER + x.length * 2),
    v = new DataView(b);
  v.setUint16(0, 1, true);
  v.setUint16(2, x.length, true);
  v.setUint32(4, rate, true);
  v.setFloat64(8, index, true);
  v.setFloat64(16, atMs ?? NaN, true);
  for (let i = 0; i < x.length; i++)
    v.setInt16(HEADER + i * 2, Math.max(-32768, Math.min(32767, Math.round(x[i] * 32767))), true);
  return b;
}
export const db = (x: Float32Array) => {
  let s = 0;
  for (const v of x) s += v * v;
  return Math.max(-120, 10 * Math.log10(s / Math.max(1, x.length) + 1e-12));
};

/** 音訊時鐘與電腦時鐘速度不同。取最近十秒內最早送達的一包推算每個樣本的時間，主執行緒忙碌造成的延遲就不會算進去。 */
export class FrameClock {
  private slots: { at: number; min: number }[] = [];
  constructor(private rate: number) {}
  /** `end` 是這包最後一個樣本之後的編號。 */
  push(end: number, now: number) {
    const v = now - (end * 1000) / this.rate,
      s = this.slots.at(-1);
    if (s && now - s.at < 1000) s.min = Math.min(s.min, v);
    else {
      this.slots.push({ at: now, min: v });
      if (this.slots.length > 10) this.slots.shift();
    }
  }
  at(index: number) {
    return Math.min(...this.slots.map((s) => s.min)) + (index * 1000) / this.rate;
  }
}
/** 主機時鐘減去本機時鐘，取往返最快的一次。 */
export class HostClock {
  private seen: { rtt: number; offset: number }[] = [];
  push(sent: number, host: number, now: number) {
    const rtt = now - sent;
    this.seen.push({ rtt, offset: host + rtt / 2 - now });
    if (this.seen.length > 15) this.seen.shift();
  }
  get offset() {
    return this.seen.length ? this.seen.reduce((a, b) => (b.rtt < a.rtt ? b : a)).offset : null;
  }
}
