/** Packet format and clock conversion for the host's `/api/v1/mic`. See docs/CONTRACTS.md. */
export const HEADER = 24;
/**
 * Little-endian: u16 version, u16 sample count, u32 sample rate, f64 number of the first sample,
 * f64 capture time (host milliseconds, NaN if unknown), i16 samples.
 */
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

/**
 * The audio clock and the computer clock run at different speeds. The time of each sample is
 * estimated from the earliest arriving packet in the last ten seconds, so delays caused by a busy
 * main thread are not counted.
 */
export class FrameClock {
  private slots: { at: number; min: number }[] = [];
  constructor(private rate: number) {}
  /** `end` is the number just after the last sample of this packet. */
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
/** Host clock minus local clock, taken from the fastest round trip. */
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
