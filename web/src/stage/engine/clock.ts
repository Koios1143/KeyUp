/** 時間換算。純函式與純類別，音訊執行緒、Worker 與畫面共用。 */

/** 從 context 時間 `at`（秒）起，位置由 `pos`（毫秒）開始以 `rate` 前進；rate 0 為停住。 */
export type Mark = { at: number; pos: number; rate: number };

/** context 時間 ↔ 歌曲位置。保留約 `keep` 秒歷史，讓延遲到達的麥克風資料也能換算。 */
export class Timeline {
  private marks: Mark[] = [];
  constructor(private keep = 4) {}
  push(m: Mark) {
    while (this.marks.length && this.marks[this.marks.length - 1].at >= m.at - 1e-9)
      this.marks.pop();
    this.marks.push(m);
    while (this.marks.length > 1 && this.marks[1].at < m.at - this.keep) this.marks.shift();
  }
  mark(at: number): Mark | null {
    for (let i = this.marks.length - 1; i >= 0; i--)
      if (this.marks[i].at <= at) return this.marks[i];
    return this.marks[0] ?? null;
  }
  /** 第一個標記之前視為停在起點。 */
  position(at: number): number {
    const m = this.mark(at);
    return m ? m.pos + Math.max(0, at - m.at) * 1000 * m.rate : 0;
  }
  rate(at: number): number {
    const m = this.mark(at);
    return m && at >= m.at ? m.rate : 0;
  }
  get list(): readonly Mark[] {
    return this.marks;
  }
  get last(): Mark | null {
    return this.marks[this.marks.length - 1] ?? null;
  }
  clear() {
    this.marks = [];
  }
}

/**
 * 估計「喇叭此刻播出的是哪個 context 時間」。
 * getOutputTimestamp 的讀數有抖動且部分瀏覽器不可靠，因此只用來慢慢修正一條平滑的時鐘。
 */
export class HeardClock {
  private t = NaN;
  private perf = 0;
  /** perfMs、contextTime 為取樣當下的讀數；stampCtx/stampPerf 來自 getOutputTimestamp；latency 為後備值（秒）。 */
  sample(
    perfMs: number,
    contextTime: number,
    latency: number,
    stampCtx?: number,
    stampPerf?: number,
  ): number {
    const back = contextTime - Math.max(0, latency);
    let raw = back;
    if (stampCtx && stampPerf) {
      const s = stampCtx + (perfMs - stampPerf) / 1000;
      // 合理範圍：不超過目前算好的聲音，也不會比後備值晚半秒以上。
      if (s <= contextTime + 0.02 && s >= back - 0.5) raw = s;
    }
    const guess = this.t + (perfMs - this.perf) / 1000;
    this.t =
      Number.isFinite(guess) && Math.abs(raw - guess) < 0.06 ? guess + (raw - guess) * 0.06 : raw;
    this.perf = perfMs;
    return this.t;
  }
  reset() {
    this.t = NaN;
  }
}

/** WebKitGTK（Linux 桌面版）每次改變影片速度都會清空畫面並停頓，看起來是黑色閃爍。 */
export const canNudge = (ua: string) =>
  !(/Linux/.test(ua) && /AppleWebKit/.test(ua) && !/Chrom|Android/.test(ua));

/** 影片追上音訊的方式：小誤差微調速度，超過 250 毫秒才跳。`nudge` 為 false 時不微調，超過 80 毫秒就跳。 */
export function videoSync(
  videoMs: number,
  audioMs: number,
  rate: number,
  nudge = true,
): { seek: number | null; rate: number } {
  const err = audioMs - videoMs;
  if (!nudge) return { seek: Math.abs(err) > 80 ? audioMs : null, rate };
  if (Math.abs(err) > 250) return { seek: audioMs, rate };
  if (Math.abs(err) < 18) return { seek: null, rate };
  const k = Math.max(-0.08, Math.min(0.08, err / 1500));
  return { seek: null, rate: Math.round(rate * (1 + k) * 1000) / 1000 };
}

/** 跟隨外部時鐘（線上房間）：回傳要不要直接跳，或速度微調係數。誤差以毫秒計。 */
export function followClock(errMs: number, slewing: boolean): { jump: boolean; slew: number } {
  const a = Math.abs(errMs);
  if (a > 120) return { jump: true, slew: 1 };
  if (a < (slewing ? 4 : 15)) return { jump: false, slew: 1 };
  return { jump: false, slew: 1 + Math.sign(errMs) * Math.min(0.006, a / 4000) };
}

export type Wire = { playing: boolean; position_ms: number; at: number; rate: number };
export const wirePosition = (t: Wire, now: number) =>
  t.playing ? t.position_ms + (now - t.at) * t.rate : t.position_ms;
/**
 * 收到伺服器的 Transport 時，判斷是不是有人要求跳到別的位置。
 * 伺服器會用我們自己回報的位置廣播，所以符合「引擎位置、上次收到的、上次回報的」任何一個都不算。
 */
export function isSeek(
  next: Wire,
  now: number,
  engineMs: number,
  known: (Wire | null)[],
  tolerance = 450,
): boolean {
  const p = wirePosition(next, now);
  if (Math.abs(p - engineMs) <= tolerance) return false;
  return !known.some((k) => k && Math.abs(wirePosition(k, now) - p) <= tolerance);
}
