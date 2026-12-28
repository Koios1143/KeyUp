import type { KeyMark } from '@/lib/api/types';
import type { Singer } from './types';

/**
 * Microphones to record. `key` is whoever is using it; a change of person starts over, so the
 * previous person's voice is not attached to someone else's score.
 */
export type Recorded = { mic: number; key: string };
/**
 * Record only when everyone on the same microphone agrees. If anyone who disagreed has no
 * microphone, record nothing, because they may be sharing one. `agreed` is the profile ids of those
 * who agreed.
 */
export function recordable(
  singers: Pick<Singer, 'source' | 'mic' | 'profile'>[],
  agreed: ReadonlySet<string>,
): Recorded[] {
  const here = singers.filter((s) => s.source !== 'remote'),
    ok = (s: (typeof here)[number]) => !!s.profile && agreed.has(s.profile.id);
  if (here.some((s) => s.mic === undefined && !ok(s))) return [];
  const by = new Map<number, typeof here>();
  for (const s of here) if (s.mic !== undefined) by.set(s.mic, [...(by.get(s.mic) ?? []), s]);
  return [...by]
    .filter(([, list]) => list.every(ok))
    .map(([mic, list]) => ({
      mic,
      key: list
        .map((s) => s.profile!.id)
        .sort()
        .join(),
    }));
}

/**
 * One finished raw voice recording. `people` are those who used this microphone, `heard` is the
 * seconds with sound; second t corresponds to song millisecond `t * 1000 * rate`.
 */
export type Voiced = {
  people: string[];
  mic: number;
  heard: number;
  wav: Blob;
  rate: number;
  keys: KeyMark[];
};
/** Anything quieter does not count as someone singing (−45 dBFS). */
const QUIET = 10 ** (-45 / 20);

/**
 * The key each section was last sung in: singing it again overwrites the earlier one. Places not
 * sung do not count.
 */
export class Keys {
  private list: { at: number; key: number | null }[] = [];
  sung(from: number, to: number, key: number) {
    const l = this.list,
      last = l[l.length - 1];
    if (
      last &&
      last.key === null &&
      Math.abs(from - last.at) < 60 &&
      l[l.length - 2]?.key === key &&
      to >= last.at
    ) {
      last.at = to;
      return;
    }
    let after: number | null = null;
    for (const m of l) if (m.at <= to) after = m.key;
    const keep = l.filter((m) => m.at < from || m.at > to),
      i = keep.findIndex((m) => m.at > to);
    keep.splice(i < 0 ? keep.length : i, 0, { at: from, key }, { at: to, key: after });
    this.list = keep.filter((m, k) => !k || m.key !== keep[k - 1].key);
  }
  marks(otherwise: number): KeyMark[] {
    const out: KeyMark[] = [];
    for (const m of this.list)
      if (m.key !== null && out[out.length - 1]?.key !== m.key)
        out.push({ at_ms: m.at, key: m.key });
    if (!out.length) return [{ at_ms: 0, key: otherwise }];
    out[0].at_ms = 0;
    return out;
  }
}

/**
 * The raw voice of one microphone, laid out by playback time: jumps, loops and pauses do not put
 * the recording out of step with the song, and unsung parts are silent.
 * Memory is allocated in one-second units; a 5 minute song takes about 29 MB.
 */
export class Take {
  private seconds = new Map<number, Int16Array<ArrayBuffer>>();
  private next = NaN;
  private end = 0;
  private loud = 0;
  /** The microphone used last */
  mic = 0;
  constructor(
    readonly key: string,
    private readonly sr: number,
  ) {}
  /**
   * `at` is the playback time (seconds) at the start of this block. When it is within 12 ms of the
   * previous block they are joined directly, so speed nudging leaves no gaps.
   */
  push(at: number, data: Float32Array) {
    const { sr } = this;
    let p = Math.round(at * sr);
    if (Math.abs(p - this.next) < sr * 0.012) p = this.next;
    for (let i = Math.max(0, -p); i < data.length; i++) {
      const k = p + i,
        s = Math.floor(k / sr);
      let b = this.seconds.get(s);
      if (!b) this.seconds.set(s, (b = new Int16Array(sr)));
      b[k - s * sr] = Math.round(Math.max(-1, Math.min(1, data[i])) * 32767);
    }
    let e = 0;
    for (const x of data) e += x * x;
    if (e > QUIET * QUIET * data.length) this.loud += data.length;
    this.next = p + data.length;
    this.end = Math.max(this.end, this.next);
  }
  get heard() {
    return this.loud / this.sr;
  }
  /** Mono 16-bit WAV; null when there is no sound. */
  wav(): Blob | null {
    if (this.end <= 0) return null;
    const { sr, end } = this,
      h = new DataView(new ArrayBuffer(44)),
      text = (o: number, s: string) => {
        for (let i = 0; i < 4; i++) h.setUint8(o + i, s.charCodeAt(i));
      };
    text(0, 'RIFF');
    h.setUint32(4, 36 + end * 2, true);
    text(8, 'WAVE');
    text(12, 'fmt ');
    h.setUint32(16, 16, true);
    h.setUint16(20, 1, true);
    h.setUint16(22, 1, true);
    h.setUint32(24, sr, true);
    h.setUint32(28, sr * 2, true);
    h.setUint16(32, 2, true);
    h.setUint16(34, 16, true);
    text(36, 'data');
    h.setUint32(40, end * 2, true);
    const quiet = new Int16Array(sr),
      parts: BlobPart[] = [h];
    for (let s = 0; s * sr < end; s++)
      parts.push((this.seconds.get(s) ?? quiet).subarray(0, Math.min(sr, end - s * sr)));
    return new Blob(parts, { type: 'audio/wav' });
  }
}
