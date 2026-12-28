import { getToken } from '@/lib/api/client';
import { concat, flacInfo, lastFrame, type FlacInfo } from './flac';
import { SR } from './timeline';

/** A fixed-size block of each track, the same as in player.worklet. */
export const CHUNK = 65536;
export type Sink = {
  pcm(index: number, data: Int16Array, upto: number): void;
  end(frames: number): void;
  progress(ratio: number): void;
};
/**
 * About 15–20 seconds of FLAC; too small wastes decode calls, too large means a longer wait before
 * playback can start.
 */
const SLICE = 1_600_000,
  FIRST = 500_000;

/** Re-cut PCM of any length into fixed sizes and convert it to 16-bit. */
export class Writer {
  private buf = new Int16Array(CHUNK * 2);
  private at = 0;
  private index = 0;
  constructor(private sink: Pick<Sink, 'pcm' | 'end'>) {}
  get frames() {
    return this.index * CHUNK + this.at;
  }
  /** l and r are floats from −1 to 1, or already 16-bit interleaved data. */
  float(l: Float32Array, r: Float32Array) {
    for (let i = 0; i < l.length;) {
      const n = Math.min(l.length - i, CHUNK - this.at),
        b = this.buf;
      for (let k = 0, p = this.at * 2; k < n; k++, p += 2) {
        const x = l[i + k] * 32767,
          y = r[i + k] * 32767;
        b[p] = x > 32767 ? 32767 : x < -32768 ? -32768 : Math.round(x);
        b[p + 1] = y > 32767 ? 32767 : y < -32768 ? -32768 : Math.round(y);
      }
      i += n;
      this.at += n;
      if (this.at === CHUNK) this.flush();
    }
  }
  ints(x: Int16Array, channels: number) {
    const frames = Math.floor(x.length / channels);
    for (let i = 0; i < frames;) {
      const n = Math.min(frames - i, CHUNK - this.at),
        b = this.buf;
      if (channels === 2) b.set(x.subarray(i * 2, (i + n) * 2), this.at * 2);
      else
        for (let k = 0, p = this.at * 2; k < n; k++, p += 2) {
          const o = (i + k) * channels;
          b[p] = x[o];
          b[p + 1] = x[o + (channels > 1 ? 1 : 0)];
        }
      i += n;
      this.at += n;
      if (this.at === CHUNK) this.flush();
    }
  }
  private flush() {
    const d = this.buf;
    this.buf = new Int16Array(CHUNK * 2);
    this.at = 0;
    this.index++;
    this.sink.pcm(this.index - 1, d, this.index * CHUNK);
  }
  end() {
    const n = this.frames;
    if (this.at) this.sink.pcm(this.index, this.buf.slice(0, this.at * 2), n);
    this.sink.end(n);
  }
}

type Wav = { start: number; channels: number };
/** Only recognizes 48 kHz 16-bit PCM; everything else is left to the browser to decode. */
export function wavInfo(b: Uint8Array): Wav | 'more' | null {
  if (b.length < 44) return 'more';
  const v = new DataView(b.buffer, b.byteOffset, b.length),
    id = (p: number) => String.fromCharCode(b[p], b[p + 1], b[p + 2], b[p + 3]);
  if (id(0) !== 'RIFF' || id(8) !== 'WAVE') return null;
  let p = 12,
    ch = 0;
  while (p + 8 <= b.length) {
    const n = v.getUint32(p + 4, true);
    if (id(p) === 'fmt ') {
      if (
        v.getUint16(p + 8, true) !== 1 ||
        v.getUint32(p + 12, true) !== SR ||
        v.getUint16(p + 22, true) !== 16
      )
        return null;
      ch = v.getUint16(p + 10, true);
    }
    if (id(p) === 'data') return ch ? { start: p + 8, channels: ch } : null;
    p += 8 + n + (n & 1);
  }
  return 'more';
}

/**
 * Download and decode one track, sending data while downloading; `ctx` must be 48 kHz, otherwise
 * the chunks have seams.
 */
export async function decodeStem(
  url: string,
  ctx: BaseAudioContext,
  sink: Sink,
  signal: AbortSignal,
): Promise<void> {
  const token = getToken(),
    res = await fetch(url, {
      signal,
      credentials: 'same-origin',
      headers: token && !/^(blob|data):/.test(url) ? { authorization: `Bearer ${token}` } : {},
    });
  if (!res.ok || !res.body) throw new Error(`HTTP ${res.status}`);
  const size = Number(res.headers.get('content-length')) || 0,
    reader = res.body.getReader(),
    out = new Writer(sink);
  let parts: Uint8Array[] = [],
    held = 0,
    got = 0,
    mode: 'unknown' | 'flac' | 'wav' | 'whole' = 'unknown',
    flac: FlacInfo | null = null,
    wav: Wav | null = null,
    sample = 0;
  // The compressed data is kept so that the whole file can be decoded if chunked decoding fails.
  const whole: Uint8Array[] = [];
  const join = () => {
    if (parts.length === 1) return parts[0];
    const o = new Uint8Array(held);
    let p = 0;
    for (const x of parts) {
      o.set(x, p);
      p += x.length;
    }
    parts = [o];
    return o;
  };
  const set = (b: Uint8Array) => {
    parts = b.length ? [b] : [];
    held = b.length;
  };
  const slice = async (b: Uint8Array, expect: number | null) => {
    const a = await ctx.decodeAudioData(concat(flac!.head, b).buffer as ArrayBuffer);
    if (signal.aborted) throw new DOMException('aborted', 'AbortError');
    if (expect !== null && Math.abs(a.length - expect) > 1) throw new Error('slice length');
    out.float(a.getChannelData(0), a.getChannelData(a.numberOfChannels > 1 ? 1 : 0));
  };
  for (;;) {
    const { done, value } = await reader.read();
    if (value) {
      got += value.length;
      parts.push(value);
      held += value.length;
      if (mode !== 'wav') whole.push(value);
      if (size) sink.progress(Math.min(0.99, got / size));
    }
    if (mode === 'unknown' && (held > 64 || done)) {
      const b = join(),
        f = flacInfo(b),
        w = f ? null : wavInfo(b);
      if (f && f !== 'more') {
        if (f.rate === SR) {
          mode = 'flac';
          flac = f;
          set(b.subarray(f.start));
        } else mode = 'whole';
      } else if (w && w !== 'more') {
        mode = 'wav';
        wav = w;
        whole.length = 0;
        set(b.subarray(w.start));
      } else if (done || (f === null && w === null)) mode = 'whole';
    }
    if (mode === 'wav' && (held > 200_000 || done)) {
      const b = join(),
        unit = wav!.channels * 2,
        n = Math.floor(b.length / unit) * unit;
      const x = b.slice(0, n);
      out.ints(new Int16Array(x.buffer), wav!.channels);
      set(b.slice(n));
    }
    if (mode === 'flac' && (held > (sample ? SLICE : FIRST) || done)) {
      try {
        const b = join();
        if (done) {
          if (b.length) await slice(b, null);
          set(new Uint8Array(0));
          if (flac!.total && Math.abs(out.frames - flac!.total) > 1)
            throw new Error('total length');
        } else {
          const cut = lastFrame(b, 0, flac!.channels, sample);
          if (cut) {
            await slice(b.slice(0, cut.at), cut.sample - sample);
            sample = cut.sample;
            set(b.slice(cut.at));
          }
        }
      } catch (e) {
        if ((e as Error).name === 'AbortError') throw e;
        mode = 'whole';
      }
    }
    if (done) break;
  }
  if (mode === 'whole') {
    const n = whole.reduce((a, b) => a + b.length, 0),
      all = new Uint8Array(n);
    let p = 0;
    for (const x of whole.splice(0)) {
      all.set(x, p);
      p += x.length;
    }
    parts = [];
    const a = await ctx.decodeAudioData(all.buffer);
    if (signal.aborted) throw new DOMException('aborted', 'AbortError');
    const again = new Writer(sink);
    again.float(a.getChannelData(0), a.getChannelData(a.numberOfChannels > 1 ? 1 : 0));
    again.end();
  } else out.end();
  sink.progress(1);
}
