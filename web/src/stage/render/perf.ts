/** Time each frame spends in JavaScript. Readable via `window.__stage.perf()`, for measurement. */
export class Perf {
  private work = new Float64Array(600);
  private gap = new Float64Array(600);
  private n = 0;
  private last = 0;
  add(now: number, ms: number) {
    const i = this.n++ % 600;
    this.work[i] = ms;
    this.gap[i] = this.last ? now - this.last : 0;
    this.last = now;
  }
  reset() {
    this.n = 0;
    this.last = 0;
  }
  read() {
    const n = Math.min(this.n, 600),
      q = (a: Float64Array, p: number) => {
        const s = [...a.subarray(0, n)].sort((x, y) => x - y);
        return Math.round((s[Math.min(n - 1, Math.floor(n * p))] ?? 0) * 100) / 100;
      },
      avg = (a: Float64Array) =>
        Math.round((a.subarray(0, n).reduce((x, y) => x + y, 0) / (n || 1)) * 100) / 100;
    return {
      frames: n,
      work: {
        avg: avg(this.work),
        p95: q(this.work, 0.95),
        p99: q(this.work, 0.99),
        max: q(this.work, 1),
      },
      interval: { avg: avg(this.gap), p95: q(this.gap, 0.95), max: q(this.gap, 1) },
    };
  }
}
