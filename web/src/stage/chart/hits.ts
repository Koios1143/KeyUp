import type { Note, Part, PitchFrame } from '@/lib/api/types';
import { noteNear, visibleNotes, type Prepared } from './prepare';

/** 誤差（半音）→ 0–1 的準確度，只用來決定音符上色，不是正式分數。 */
export const credit = (semitones: number) => { const c = Math.abs(semitones); return c <= 0.35 ? 1 : Math.max(0, 1 - (c - 0.35) / 0.85); };

/** 決定要把歌聲移幾個八度畫在譜上。唱得高或低一個八度都算對，但不能每一格亂跳，所以要連續一段時間才換。 */
export class OctaveFold {
  octave = 0; private want = 0; private held = 0; private started = false;
  push(midi: number, ref: number, dt: number): number {
    const o = Math.round((ref - midi) / 12); if (!this.started) { this.started = true; this.octave = o; }
    // 只差一點點就在分界上時不換
    if (o !== this.octave && Math.abs(midi + this.octave * 12 - ref) > 7) { if (o === this.want) this.held += dt; else { this.want = o; this.held = dt; } if (this.held >= 120) { this.octave = o; this.held = 0; } } else this.held = 0;
    return midi + this.octave * 12;
  }
  reset() { this.started = false; this.held = 0; }
}

export type Hit = { a: number; b: number; c: number };
export type TrailPoint = { t: number; /** 已折到譜面八度並扣掉移調；NaN 為沒唱 */ m: number };
/** 一位歌手的即時軌跡與每個音的命中區段。重唱同一段時會覆寫。 */
export class Track {
  readonly hits = new Map<Note, Hit[]>(); readonly trail: TrailPoint[] = []; last = NaN; private fold = new OctaveFold(); private ref: number | null = null;
  constructor(readonly part: Part, readonly scorePart: Part, private readonly chart: Prepared) {}
  push(frames: PitchFrame[], key: number) {
    for (const f of frames) {
      const prev = this.last, dt = f.t_ms - prev; if (dt < -30 || dt > 600) this.clearFrom(f.t_ms); const gap = Number.isFinite(dt) && dt > 0 && dt < 60 ? dt : 10; this.last = f.t_ms;
      const near = noteNear(this.chart, f.t_ms, this.scorePart), midi = f.midi == null || f.confidence < 0.2 ? NaN : f.midi - key; if (near) this.ref = near.midi;
      const m = Number.isNaN(midi) ? NaN : this.ref === null ? midi : this.fold.push(midi, this.ref, gap); this.trail.push({ t: f.t_ms, m }); if (this.trail.length > 900) this.trail.splice(0, 300);
      if (Number.isNaN(m)) continue; const [i, j] = visibleNotes(this.chart, f.t_ms, f.t_ms);
      for (let k = i; k < j; k++) {
        const n = this.chart.notes[k]; if (f.t_ms < n.start_ms || f.t_ms >= n.end_ms || (this.scorePart !== 'all' && n.part !== 'all' && n.part !== this.scorePart)) continue;
        const c = credit(m - n.midi); if (c < 0.3) continue; const a = Math.max(n.start_ms, f.t_ms - gap), list = this.hits.get(n), l = list?.[list.length - 1];
        if (l && a - l.b < 35 && Math.abs(l.c - c) < 0.25) l.b = f.t_ms; else if (list) list.push({ a, b: f.t_ms, c }); else this.hits.set(n, [{ a, b: f.t_ms, c }]);
      }
    }
  }
  /** 位置跳回去：之後的命中要重新唱，之前的保留。 */
  clearFrom(t: number) { for (const [n, h] of this.hits) if (n.end_ms > t) { const keep = h.filter((x) => x.b <= t); if (keep.length) this.hits.set(n, keep); else this.hits.delete(n); } this.trail.length = 0; this.fold.reset(); this.ref = null; }
}
