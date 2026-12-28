import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { FromWorker, ToWorker, Voice } from './analysis.worker';

class FakeScorer {
  static all: FakeScorer[] = [];
  freed = false;
  done = false;
  frames = 0;
  constructor(
    public chart: string,
    public part: string,
    public key: number,
  ) {
    FakeScorer.all.push(this);
  }
  push() {
    this.frames++;
    return undefined;
  }
  setKey(k: number) {
    this.key = k;
  }
  setRate() {}
  seek() {}
  finish() {
    this.done = true;
    return JSON.stringify({ total: FakeScorer.all.indexOf(this) });
  }
  free() {
    this.freed = true;
  }
}
vi.mock('./dsp', () => ({
  loadDsp: async () => ({
    wasm: true,
    scorer: FakeScorer,
    bleed: null,
    detector: () => ({ push: () => 0, reset() {} }),
    voice: () => ({ push: () => 0, reset() {} }),
  }),
  parseLive: JSON.parse,
}));
const out: FromWorker[] = [],
  scope = {
    postMessage: (m: FromWorker) => void out.push(m),
    onmessage: null as ((e: { data: ToWorker }) => void) | null,
  };
vi.stubGlobal('self', scope);

const chart = (n = 1) =>
  ({
    notes: Array.from({ length: n }, (_, i) => ({
      start_ms: i * 100,
      end_ms: i * 100 + 90,
      midi: 60,
      part: 'all',
    })),
    lines: [],
    offset_ms: 0,
  }) as never;
const v = (who: string, mic: number | null, scorePart = 'all'): Voice => ({
    who,
    part: who as never,
    scorePart: scorePart as never,
    mic,
  }),
  live = () => FakeScorer.all.filter((s) => !s.freed && !s.done);
const send = async (m: ToWorker) => {
  scope.onmessage!({ data: m });
  for (let i = 0; i < 6; i++) await Promise.resolve();
};
const load = (voices: Voice[], x: object = {}) =>
  send({
    t: 'load',
    chart: chart(),
    f0: null,
    voices,
    remote: [],
    key: 0,
    rate: 1,
    difficulty: 'normal',
    scoring: true,
    shared: false,
    keep: true,
    ...x,
  } as ToWorker);
const finish = async () => {
  out.length = 0;
  await send({ t: 'finish', id: 1 });
  return (
    out.find((m) => m.t === 'finished') as { results: { who: string; score: { total: number } }[] }
  ).results.map((r) => [r.who, r.score.total]);
};

describe('analysis worker', () => {
  beforeEach(async () => {
    vi.resetModules();
    FakeScorer.all = [];
    await import('./analysis.worker');
    await send({ t: 'init', sr: 48000, player: { postMessage() {} } as never });
  });
  it('keeps every score when only microphones change', async () => {
    await load([v('a', 0), v('b', 1)]);
    await load([v('a', 0), v('b', 2)]);
    expect(FakeScorer.all).toHaveLength(2);
    expect(live()).toHaveLength(2);
  });
  it('keeps the score of a singer whose microphone goes away and comes back', async () => {
    await load([v('a', 0), v('b', 1)]);
    await load([v('a', 0), v('b', null)]);
    await load([v('a', 0), v('b', 1)]);
    expect(FakeScorer.all).toHaveLength(2);
    await load([v('a', 0), v('b', null)]);
    expect(await finish()).toEqual([
      ['a', 0],
      ['b', 1],
    ]);
  });
  it('adds a singer without touching the others, and drops one who left', async () => {
    await load([v('a', 0)]);
    await load([v('a', 0), v('b', 1)]);
    expect(FakeScorer.all.map((s) => s.freed)).toEqual([false, false]);
    await load([v('b', 1)]);
    expect(FakeScorer.all.map((s) => s.freed)).toEqual([true, false]);
  });
  it('starts again for other lines, another chart, a shared microphone, or a new song', async () => {
    await load([v('a', 0)]);
    await load([v('a', 0, 'a')]);
    expect(FakeScorer.all.map((s) => s.freed)).toEqual([true, false]);
    for (const x of [
      { chart: chart(2) },
      { chart: chart(2), shared: true },
      { chart: chart(2), shared: true, keep: false },
    ]) {
      const n = FakeScorer.all.length;
      await load([v('a', 0, 'a')], x);
      expect(FakeScorer.all).toHaveLength(n + 1);
      expect(live()).toHaveLength(1);
    }
  });
  it('a kept score follows a key change made while the microphone was away', async () => {
    await load([v('a', 0)]);
    await load([v('a', null)]);
    await send({ t: 'tune', key: 3, rate: 1 });
    await load([v('a', 0)], { key: 3 });
    expect(FakeScorer.all).toHaveLength(1);
    expect(FakeScorer.all[0].key).toBe(3);
  });
  it('keeps the dry voice of chosen microphones at the position of the song', async () => {
    const player = { postMessage() {}, onmessage: null as ((e: { data: object }) => void) | null },
      port = () => ({ close() {}, onmessage: null as ((e: { data: object }) => void) | null }),
      a = port(),
      b = port();
    await send({ t: 'init', sr: 48000, player: player as never });
    await send({ t: 'options', rt: 0.1, bleed: false, fill: false, fillTo: 1 });
    await send({ t: 'mic', index: 0, port: a as never });
    await send({ t: 'mic', index: 1, port: b as never });
    await load([v('a', 0), v('b', 1)], { rate: 0.5 });
    const say = (p: typeof a, sec: number) =>
        p.onmessage!({
          data: { frame: Math.round(sec * 48000), data: new Float32Array(480).fill(0.5) },
        }),
      voices = async () => {
        out.length = 0;
        await send({ t: 'voices', id: 3 });
        return (out[0] as { list: { people: string[]; heard: number; wav: Blob }[] }).list;
      };
    await send({ t: 'record', mics: [{ mic: 0, key: 'a' }], people: ['a'] });
    say(a, 1);
    player.onmessage!({ data: { t: 'mark', mark: { at: 2, pos: 4000, rate: 0.5 } } });
    say(a, 2.05);
    say(a, 2.6);
    say(b, 2.6); // 2.05: heard before playback started, so it is not recorded.
    const [x, ...rest] = await voices();
    expect(rest).toEqual([]);
    expect(x.people).toEqual(['a']);
    // The heard position is 4000 + 500 × 0.5 = 4250 ms; at half speed the recording is twice as
    // long, at 8.5 seconds.
    const pcm = new Int16Array(await x.wav.arrayBuffer(), 44);
    expect(pcm.length).toBe(8.51 * 48000);
    expect(pcm.findIndex((n) => n !== 0)).toBe(8.5 * 48000);
    say(a, 2.7);
    await send({ t: 'record', mics: [], people: [] });
    say(a, 2.8);
    expect(await voices()).toEqual([]); // Consent withdrawn: discard immediately.
  });
  it('starts a new score after the result', async () => {
    await load([v('a', 0)]);
    await finish();
    await load([v('a', 0)]);
    expect(FakeScorer.all).toHaveLength(2);
  });
});
