import { describe, expect, it } from 'vitest';
import { calibrate, chirp } from './calibrate';
import {
  canNudge,
  followClock,
  HeardClock,
  isSeek,
  Timeline,
  videoSync,
  wirePosition,
} from './clock';
import { CHUNK, wavInfo, Writer } from './decode';
import { NsdfDetector } from './detector';
import { guardOn, matchDevice } from './mics';
import { FillIn } from './fillin';
import { flacFrame } from './flac';
import { Splice } from './timeline';
import type { Chart, Part } from '@/lib/api/types';

describe('timeline', () => {
  const t = new Timeline();
  t.push({ at: 10, pos: 0, rate: 1 });
  t.push({ at: 12, pos: 2000, rate: 0.5 });
  t.push({ at: 14, pos: 3000, rate: 0 });
  t.push({ at: 15, pos: 60000, rate: 1 });
  it('maps audio time to song time across changes', () => {
    expect([9, 10, 11, 13, 14.5, 16].map((x) => t.position(x))).toEqual([
      0, 0, 1000, 2500, 3000, 61000,
    ]);
    expect(t.rate(14.5)).toBe(0);
    expect(t.rate(9)).toBe(0);
  });
  it('drops marks that a newer one overrides', () => {
    const u = new Timeline();
    u.push({ at: 1, pos: 0, rate: 1 });
    u.push({ at: 5, pos: 9000, rate: 1 });
    u.push({ at: 3, pos: 2000, rate: 0 });
    expect(u.position(6)).toBe(2000);
  });
  it('keeps enough history for late microphone audio', () => {
    const u = new Timeline(4);
    for (let i = 0; i < 100; i++) u.push({ at: i, pos: i * 1000, rate: 1 });
    expect(u.position(96.5)).toBe(96500);
  });
});

describe('heard clock', () => {
  it('is smooth and lands on the reported output time despite jitter', () => {
    const h = new HeardClock();
    let s = 3;
    const r = () => (s = (s * 16807) % 2147483647) / 2147483647 - 0.5;
    let last = -1,
      worst = 0;
    for (let i = 0; i < 600; i++) {
      const ms = i * 16.67,
        ctx = Math.floor((ms / 1000 + 0.05) / 0.00267) * 0.00267,
        x = h.sample(ms, ctx, 0.05, ms / 1000 + r() * 0.01, ms);
      expect(x).toBeGreaterThan(last);
      last = x;
      if (i > 60) worst = Math.max(worst, Math.abs(x - ms / 1000));
    }
    expect(worst).toBeLessThan(0.003);
  });
  it('falls back to outputLatency when the timestamp is nonsense', () => {
    const h = new HeardClock();
    expect(h.sample(0, 5, 0.04, 0, 0)).toBeCloseTo(4.96);
    const g = new HeardClock();
    expect(g.sample(1000, 5, 0.04, 99, 1000)).toBeCloseTo(4.96);
  });
  it('jumps when the context was suspended', () => {
    const h = new HeardClock();
    h.sample(0, 1, 0);
    expect(h.sample(16, 9, 0)).toBe(9);
  });
});

describe('video and room sync', () => {
  it('nudges small errors and seeks large ones', () => {
    expect(videoSync(1000, 1010, 1)).toEqual({ seek: null, rate: 1 });
    expect(videoSync(1000, 1100, 1).rate).toBeGreaterThan(1);
    expect(videoSync(1100, 1000, 1).rate).toBeLessThan(1);
    expect(videoSync(1000, 1300, 1).seek).toBe(1300);
    expect(videoSync(1000, 1005, 0.75).rate).toBe(0.75);
  });
  it('never changes the speed where that blanks the picture', () => {
    expect(videoSync(1000, 1070, 1, false)).toEqual({ seek: null, rate: 1 });
    expect(videoSync(1000, 1100, 0.8, false)).toEqual({ seek: 1100, rate: 0.8 });
    expect(
      canNudge(
        'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15',
      ),
    ).toBe(false);
    expect(
      canNudge(
        'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36',
      ),
    ).toBe(true);
    expect(
      canNudge(
        'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15',
      ),
    ).toBe(true);
  });
  it('converges', () => {
    let v = 0,
      a = 200;
    for (let i = 0; i < 400; i++) {
      const r = videoSync(v, a, 0.8);
      expect(r.seek).toBeNull();
      v += 50 * r.rate;
      a += 50 * 0.8;
    }
    expect(Math.abs(a - v)).toBeLessThan(20);
  });
  it('follows a room clock without audible jumps', () => {
    expect(followClock(5, false)).toEqual({ jump: false, slew: 1 });
    expect(followClock(300, false).jump).toBe(true);
    expect(followClock(30, false).slew).toBeGreaterThan(1);
    expect(followClock(-30, false).slew).toBeLessThan(1);
    expect(Math.abs(followClock(100, true).slew - 1)).toBeLessThan(0.0061);
  });
});

describe('server transport', () => {
  const wire = (position_ms: number, at: number, playing = true) => ({
    position_ms,
    at,
    playing,
    rate: 1,
  });
  it('extrapolates', () => {
    expect(wirePosition({ ...wire(1000, 500), rate: 0.5 }, 1500)).toBe(1500);
    expect(wirePosition(wire(1000, 500, false), 1500)).toBe(1000);
  });
  it('treats an unknown position as a seek', () => {
    expect(isSeek(wire(60000, 1000), 1000, 5000, [wire(5000, 1000)])).toBe(true);
  });
  it('ignores echoes of our own reports after a loop', () => {
    expect(isSeek(wire(20000, 1000), 1100, 10050, [wire(19000, 0), null])).toBe(false);
    expect(isSeek(wire(5100, 1000), 1000, 5000, [])).toBe(false);
  });
});

describe('loops', () => {
  /**
   * Expand the segments into the song position of each sample, taking the side with the higher
   * volume.
   */
  const play = (s: Splice, v: number, n: number) => {
    const pos = new Array<number>(n).fill(NaN),
      g = new Array<number>(n).fill(0),
      sum = new Array<number>(n).fill(0);
    s.read(v, n, (o, song, len, a, b) => {
      for (let i = 0; i < len; i++) {
        const k = a + ((b - a) * i) / len;
        sum[o + i] += k;
        if (k > g[o + i]) {
          g[o + i] = k;
          pos[o + i] = song + i;
        }
      }
    });
    return { pos, sum };
  };
  it('is the identity without rules', () => {
    const s = new Splice(500, null),
      r = play(s, 0, 1000);
    expect(r.pos[0]).toBe(500);
    expect(r.pos[999]).toBe(1499);
    expect(s.frame(200)).toBe(700);
    expect(s.end(5000)).toBe(4500);
  });
  it('loops exactly and keeps the level through the crossfade', () => {
    const s = new Splice(10000, [10000, 20000]);
    const all: number[] = [],
      lv: number[] = [];
    for (let v = 0; v < 25600; v += 128) {
      const r = play(s, v, 128);
      all.push(...r.pos);
      lv.push(...r.sum);
    }
    expect(all[10000]).toBe(10000);
    expect(all[9000]).toBe(19000);
    expect(all[15000]).toBe(15000);
    expect(all[20000]).toBe(10000);
    expect(Math.min(...lv)).toBeGreaterThan(0.99);
    expect(Math.max(...lv)).toBeLessThan(1.01);
    expect(s.end(1e9)).toBeNull();
  });
  it('gives the same result whatever the block size', () => {
    const a = new Splice(0, [4000, 12000]),
      b = new Splice(0, [4000, 12000]),
      x: number[] = [],
      y: number[] = [];
    for (let v = 0; v < 30720; v += 128) x.push(...play(a, v, 128).pos);
    for (let v = 0; v < 30720; v += 1024) y.push(...play(b, v, 1024).pos);
    expect(x).toEqual(y);
  });
  it('reads overlapping windows the way the stretcher does', () => {
    const a = new Splice(0, [0, 9600]);
    let ok = true;
    for (let v = -7200; v < 40000; v += 100) {
      const r = play(a, v, 7200);
      for (let i = 0; i < 7200; i += 50) if (v + i >= 0 && Number.isNaN(r.pos[i])) ok = false;
    }
    expect(ok).toBe(true);
  });
  it('accepts a new loop ahead of the playhead but not behind it', () => {
    const s = new Splice(0, null);
    play(s, 0, 48000);
    expect(s.setLoop([0, 96000], 47000)).toBe(true);
    expect(s.setLoop([0, 20000], 47000)).toBe(false);
  });
});

describe('decoding', () => {
  it('rechunks to fixed blocks without losing samples', () => {
    const got: Int16Array[] = [];
    let total = 0;
    const w = new Writer({
        pcm: (i, d) => {
          got[i] = d;
        },
        end: (n) => {
          total = n;
        },
      }),
      ramp = Float32Array.from({ length: 100000 }, (_, i) => ((i % 2000) - 1000) / 2000);
    for (let i = 0; i < ramp.length; i += 777) {
      const s = ramp.subarray(i, i + 777);
      w.float(s, s);
    }
    w.end();
    expect(total).toBe(100000);
    expect(got.length).toBe(2);
    expect(got[0].length).toBe(CHUNK * 2);
    expect(got[1].length).toBe((100000 - CHUNK) * 2);
    for (const i of [0, 5, CHUNK - 1, CHUNK, 99999])
      expect(got[Math.floor(i / CHUNK)][(i % CHUNK) * 2]).toBe(Math.round(ramp[i] * 32767));
  });
  it('clips instead of wrapping', () => {
    let d: Int16Array = new Int16Array(0);
    const w = new Writer({
      pcm: (_, x) => {
        d = x;
      },
      end() {},
    });
    w.float(Float32Array.of(1.5, -1.5), Float32Array.of(1, -1));
    w.end();
    expect([...d]).toEqual([32767, 32767, -32768, -32767]);
  });
  it('recognises only 48 kHz 16-bit WAV', () => {
    const b = new Uint8Array(60),
      v = new DataView(b.buffer),
      s = (p: number, x: string) => [...x].forEach((c, i) => (b[p + i] = c.charCodeAt(0)));
    s(0, 'RIFF');
    s(8, 'WAVE');
    s(12, 'fmt ');
    v.setUint32(16, 16, true);
    v.setUint16(20, 1, true);
    v.setUint16(22, 2, true);
    v.setUint32(24, 48000, true);
    v.setUint16(34, 16, true);
    s(36, 'data');
    expect(wavInfo(b)).toEqual({ start: 44, channels: 2 });
    v.setUint32(24, 44100, true);
    expect(wavInfo(b)).toBeNull();
  });
  it('rejects bytes that only look like a FLAC frame', () => {
    let s = 1,
      hits = 0;
    const b = new Uint8Array(1 << 20);
    for (let i = 0; i < b.length; i++) {
      s = (s * 16807) % 2147483647;
      b[i] = s & 255;
    }
    for (let i = 0; i < b.length - 16; i++) if (b[i] === 255 && flacFrame(b, i, 2) >= 0) hits++;
    expect(hits).toBeLessThan(3);
  });
});

/** Synthetic singing voice with harmonics. */
function voice(midi: (t: number) => number, sec: number, sr = 48000, noise = 0) {
  let ph = 0,
    s = 9;
  const out = new Float32Array(Math.round(sec * sr));
  for (let i = 0; i < out.length; i++) {
    ph += (440 * 2 ** ((midi(i / sr) - 69) / 12)) / sr;
    s = (s * 16807) % 2147483647;
    out[i] =
      0.2 *
        (Math.sin(2 * Math.PI * ph) +
          0.6 * Math.sin(4 * Math.PI * ph) +
          0.35 * Math.sin(6 * Math.PI * ph)) +
      noise * (s / 1073741824 - 1);
  }
  return out;
}
const detect = (x: Float32Array, sr = 48000) => {
  const d = new NsdfDetector(sr),
    out: { t: number; m: number }[] = [];
  for (let i = 0; i < x.length; i += 480) {
    const n = d.push(x.subarray(i, i + 480));
    for (let k = 0; k < n; k++) out.push({ t: d.tMs(k), m: d.midi(k) });
  }
  return out;
};
describe('fallback pitch detector', () => {
  for (const sr of [44100, 48000])
    it(`is within 5 cents from A2 to C6 at ${sr} Hz`, () => {
      for (let m = 45; m <= 84; m += 3) {
        const f = detect(
          voice(() => m, 0.4, sr),
          sr,
        ).filter((x) => x.t > 60 && x.t < 340);
        expect(f.length).toBeGreaterThan(20);
        for (const x of f) expect(Math.abs(x.m - m), `midi ${m}`).toBeLessThan(0.05);
      }
    });
  it('follows vibrato in time', () => {
    const f = (t: number) => 64 + 0.5 * Math.sin(2 * Math.PI * 5.5 * t),
      out = detect(voice(f, 1)).filter((x) => x.t > 100 && x.t < 900);
    const err = out.map((x) => Math.abs(x.m - f(x.t / 1000)));
    expect(err.reduce((a, b) => a + b, 0) / err.length).toBeLessThan(0.12);
  });
  it('stays silent on silence and noise', () => {
    expect(detect(new Float32Array(24000)).every((x) => Number.isNaN(x.m))).toBe(true);
    const n = detect(
      voice(() => 60, 0.5).map(
        (_, i) => 0.05 * (Math.sin(i * i * 0.37) + Math.sin(i * 12.9898 * i)),
      ),
    );
    expect(n.filter((x) => !Number.isNaN(x.m)).length / n.length).toBeLessThan(0.1);
  });
  it('works with background noise', () => {
    const f = detect(voice(() => 57, 0.6, 48000, 0.02)).filter((x) => x.t > 60 && x.t < 540);
    expect(f.filter((x) => Math.abs(x.m - 57) < 0.15).length / f.length).toBeGreaterThan(0.95);
  });
});

describe('latency calibration', () => {
  it('finds the delay in noise', () => {
    const sr = 48000,
      c = chirp(sr),
      rec = new Float32Array(sr * 6);
    let s = 5;
    for (let i = 0; i < rec.length; i++) {
      s = (s * 16807) % 2147483647;
      rec[i] = 0.01 * (s / 1073741824 - 1);
    }
    const clicks = [0, 1, 2, 3, 4].map((i) => 100.2 + i);
    for (const at of clicks) {
      const o = Math.round((at - 100 + 0.0873) * sr);
      c.forEach((x, i) => {
        rec[o + i] += x * 0.1;
      });
    }
    const r = calibrate(rec, 100, sr, clicks);
    expect(r.roundTripMs).toBeCloseTo(87.3, 0);
    expect(r.confidence).toBe(1);
  });
  it('admits when nothing was heard', () => {
    expect(calibrate(new Float32Array(48000 * 3), 0, 48000, [0.2, 1, 1.8]).confidence).toBe(0);
  });
});

describe('fill-in', () => {
  const chart = (n: [number, number, Part][]): Chart => ({
    version: 1,
    song_id: '',
    lines: [],
    notes: n.map(([a, b, part]) => ({ start_ms: a, end_ms: b, part, midi: 60, confidence: 1 })),
    offset_ms: 0,
    beats_ms: [],
    downbeats_ms: [],
  });
  const run = (f: FillIn, a: number, b: number, v: (p: Part) => boolean | null) => {
    for (let t = a; t < b; t += 10) f.update(t, 10, v);
    return f.level;
  };
  it('steps in when nobody sings and leaves when somebody does', () => {
    const f = new FillIn(chart([[1000, 5000, 'a']]));
    expect(run(f, 0, 1300, () => false)).toBeLessThan(0.05);
    expect(run(f, 1300, 2500, () => false)).toBeGreaterThan(0.95);
    expect(run(f, 2500, 3500, () => true)).toBeLessThan(0.05);
  });
  it('fills the part without a microphone', () => {
    const f = new FillIn(
        chart([
          [1000, 2000, 'a'],
          [3000, 4000, 'b'],
        ]),
      ),
      v = (p: Part) => (p === 'a' ? true : null);
    expect(run(f, 0, 1900, v)).toBeLessThan(0.05);
    expect(run(f, 1900, 3500, v)).toBeGreaterThan(0.95);
  });
});

describe('feedback guard', () => {
  it('is on by itself only when this device plays the voice', () => {
    const on = (
      monitor: 'off' | 'software' | 'hardware',
      own: boolean | null,
      room: boolean | null,
    ) => guardOn({ monitor, feedbackGuard: own }, room);
    expect([on('software', null, null), on('hardware', null, null), on('off', true, true)]).toEqual(
      [true, false, false],
    );
  });
  it('lets the room decide over the device', () => {
    expect(guardOn({ monitor: 'software', feedbackGuard: true }, false)).toBe(false);
    expect(guardOn({ monitor: 'hardware', feedbackGuard: false }, true)).toBe(true);
    expect(guardOn({ monitor: 'software', feedbackGuard: false }, null)).toBe(false);
  });
});
describe('matchDevice', () => {
  const devs = [
      { id: '', label: '預設' },
      { id: 'abc', label: 'USB Audio CODEC (08bb:2902)' },
    ],
    m = { deviceId: 'wasapi-1', label: 'USB Audio CODEC', channel: 1, foreign: true };
  it('matches a server device by name', () =>
    expect(matchDevice(m, 1, devs)).toEqual({ deviceId: 'abc', channel: 1 }));
  it('falls back to the default input for the first microphone only', () => {
    const x = { ...m, label: '麥克風 1' };
    expect(matchDevice(x, 0, devs)).toEqual({ deviceId: '', channel: 0 });
    expect(matchDevice(x, 1, devs)).toBeNull();
  });
  it('keeps a device chosen in this browser', () =>
    expect(matchDevice({ ...m, foreign: false }, 0, devs)).toEqual({
      deviceId: 'wasapi-1',
      channel: 1,
    }));
});
