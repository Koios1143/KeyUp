import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fakeContext, fakeMicrophones, FakeWorker, settle } from './testing/audio';

vi.mock('./analysis.worker?worker', async () => ({
  default: (await import('./testing/audio')).FakeWorker,
}));
vi.mock('./player.worklet?worker&url', () => ({ default: 'player.js' }));
vi.mock('./voice', async () => (await import('./testing/audio')).fakeVoice());
/** When set, the test decides when each file finishes loading. */
const files = vi.hoisted(() => ({
  held: null as null | { url: string; end: () => void; signal: AbortSignal }[],
}));
vi.mock('./decode', () => ({
  decodeStem: async (
    url: string,
    _c: unknown,
    s: { end(n: number): void },
    signal: AbortSignal,
  ) => {
    if (files.held) files.held.push({ url, end: () => s.end(48000), signal });
    else s.end(48000);
  },
}));
import { BrowserEngine, singerKey } from './browser';
import type { Singer } from './types';

const singer = (part: 'a' | 'b', x: Partial<Singer> = {}): Singer => ({
  part,
  scorePart: 'all',
  profile: { id: `p${part}` } as never,
  source: 'local',
  mic: 0,
  ...x,
});
const src = {
    song: {
      id: 's',
      duration_ms: 1000,
      sections: [],
      stems: { original: { path: 'a.flac', gain_db: 0 } },
    } as never,
    chart: null,
  },
  opts = { singers: [singer('a')], difficulty: 'normal' as const };
describe('BrowserEngine', () => {
  let ready!: () => void, e: BrowserEngine;
  beforeEach(() => {
    fakeMicrophones();
    vi.spyOn(console, 'error').mockImplementation(() => {});
    vi.stubGlobal(
      'AudioContext',
      class {
        constructor() {
          return Object.assign(fakeContext(), {
            state: 'running',
            audioWorklet: {
              addModule: () =>
                new Promise<void>((r) => {
                  ready = r;
                }),
            },
            resume: async () => {},
            close: async () => {},
          });
        }
      },
    );
    e = new BrowserEngine();
  });
  afterEach(() => {
    vi.useRealTimers();
    e.dispose();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });
  const loads = () => FakeWorker.last.got.filter((m) => m.t === 'load');

  it('uses the singers that were chosen while the audio engine was starting', async () => {
    const p = e.load(src, opts);
    e.setSingers([singer('a', { mic: 2 }), singer('b', { source: 'none', mic: undefined })], null, {
      shared: true,
    });
    expect(loads()).toHaveLength(0);
    ready();
    await p;
    expect(loads()).toHaveLength(1);
    expect(loads()[0]).toMatchObject({ shared: true, voices: [{ mic: 2 }, { mic: null }] });
  });
  it('catches up with an online room in one jump, however late the speakers are', async () => {
    const p = e.load(src, opts);
    ready();
    await p;
    vi.useFakeTimers();
    const t0 = performance.now(),
      room = () => 5000 + performance.now() - t0,
      seeks: number[] = [],
      say = (pos: number) =>
        (e as unknown as { fromPlayer(m: unknown): void }).fromPlayer({
          t: 'mark',
          mark: { at: e.ctx.currentTime, pos, rate: 1 },
          reason: 'seek',
        });
    Object.defineProperties(e.ctx, {
      currentTime: { get: () => 10 + (performance.now() - t0) / 1000 },
      outputLatency: { value: 0.32 },
    });
    say(0);
    vi.spyOn(
      e as unknown as { play(m: { t: string; pos: number }): void },
      'play',
    ).mockImplementation((m) => {
      if (m.t !== 'seek') return;
      seeks.push(m.pos);
      say(m.pos);
    });
    e.follow(room);
    vi.advanceTimersByTime(7000);
    expect(seeks).toHaveLength(1);
    expect(Math.abs(e.position() - room())).toBeLessThan(25);
    e.follow(null);
  });
  it('matches results to the singer, not to the colour', async () => {
    const p = e.load(src, opts);
    ready();
    await p;
    const got = e.finish();
    const id = (FakeWorker.last.got.at(-1) as { id: number }).id;
    FakeWorker.last.say({
      t: 'finished',
      id,
      results: [
        { who: singerKey(singer('a')), score: {} as never },
        { who: 'b|gone|', score: {} as never },
      ],
    });
    expect((await got).map((x) => x.singer.part)).toEqual(['a']);
  });
  describe('with only one voice of a duet as the guide', () => {
    const a = (path: string, gain_db = 0) => ({ path, gain_db }),
      duet = {
        song: {
          id: 's',
          duration_ms: 1000,
          sections: [],
          stems: {
            instrumental: a('i'),
            vocals: a('v'),
            lead: a('l'),
            backing: a('b'),
            male: a('m', -20),
            female: a('f'),
          },
        } as never,
        chart: null,
      },
      mix = { instrumental: 1, lead: 0.5, backing: 0.5, mic: 1 };
    let gains: number[][];
    beforeEach(async () => {
      gains = [];
      vi.spyOn(
        e as unknown as { play(m: { t: string; g: number[] }): void },
        'play',
      ).mockImplementation((m) => {
        if (m.t === 'gain') gains.push(m.g);
      });
    });
    afterEach(() => {
      files.held = null;
    });
    it('swaps the lead for that voice, silently, and leaves the backing vocals out', async () => {
      const p = e.load(duet, opts);
      ready();
      await p;
      e.setTune({ mix });
      expect(gains.at(-1)).toEqual([1, 0.5, 0.5]);
      files.held = [];
      e.setTune({ voice: 'male' });
      expect(gains.at(-1)).toEqual([1, 0, 0]);
      expect(files.held.map((f) => f.url.endsWith('/m'))).toEqual([true]);
      files.held[0].end();
      expect(gains.at(-1)![1]).toBeCloseTo(0.05);
      e.setTune({ voice: 'female' });
      e.setTune({ voice: null });
      expect(files.held[1].signal.aborted).toBe(true);
      files.held[1].end();
      expect(gains.at(-1)).toEqual([1, 0, 0.5]);
      files.held[2].end();
      expect(gains.at(-1)).toEqual([1, 0.5, 0.5]);
    });
    it('waits for the lead that is still being read', async () => {
      files.held = [];
      const p = e.load(duet, opts);
      ready();
      await settle();
      e.setTune({ mix, voice: 'male' });
      expect(files.held).toHaveLength(3);
      expect(gains.at(-1)).toEqual([1, 0, 0]);
      e.setTune({ voice: null });
      expect(gains.at(-1)).toEqual([1, 0.5, 0.5]);
      e.setTune({ voice: 'male' });
      for (const f of files.held.slice(0, 3)) f.end();
      await p;
      expect(files.held[3].url.endsWith('/m')).toBe(true);
      files.held[3].end();
      expect(gains.at(-1)![1]).toBeCloseTo(0.05);
    });
    it('ignores it in songs whose voices are not separated', async () => {
      const p = e.load(src, opts);
      ready();
      await p;
      e.setTune({ mix, voice: 'male' });
      expect(gains.at(-1)).toEqual([1, 0, 0]);
    });
  });
  it('gives up on scores when the analysis module does not answer', async () => {
    vi.useFakeTimers();
    let done: unknown;
    void e.finish().then((r) => {
      done = r;
    });
    await vi.advanceTimersByTimeAsync(4900);
    expect(done).toBeUndefined();
    await vi.advanceTimersByTimeAsync(200);
    expect(done).toEqual([]);
  });
  it('does not wait at all when the analysis module could not load', async () => {
    let done: unknown;
    void e.finish().then((r) => {
      done = r;
    });
    FakeWorker.last.onerror!({ message: 'chunk' });
    await settle();
    expect(done).toEqual([]);
    expect(await e.finish()).toEqual([]);
  });
});
