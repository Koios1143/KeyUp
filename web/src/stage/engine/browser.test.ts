import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fakeContext, fakeMicrophones, FakeWorker, settle } from './testing/audio';

vi.mock('./analysis.worker?worker', async () => ({ default: (await import('./testing/audio')).FakeWorker }));
vi.mock('./player.worklet?worker&url', () => ({ default: 'player.js' }));
vi.mock('./voice', async () => (await import('./testing/audio')).fakeVoice());
vi.mock('./decode', () => ({ decodeStem: async (_u: string, _c: unknown, s: { end(n: number): void }) => s.end(48000) }));
import { BrowserEngine, singerKey } from './browser';
import type { Singer } from './types';

const singer = (part: 'a' | 'b', x: Partial<Singer> = {}): Singer => ({ part, scorePart: 'all', profile: { id: `p${part}` } as never, source: 'local', mic: 0, ...x });
const src = { song: { id: 's', duration_ms: 1000, sections: [], stems: { original: { path: 'a.flac', gain_db: 0 } } } as never, chart: null }, opts = { singers: [singer('a')], difficulty: 'normal' as const };
describe('BrowserEngine', () => {
  let ready!: () => void, e: BrowserEngine;
  beforeEach(() => { fakeMicrophones(); vi.spyOn(console, 'error').mockImplementation(() => {}); vi.stubGlobal('AudioContext', class { constructor() { return Object.assign(fakeContext(), { state: 'running', audioWorklet: { addModule: () => new Promise<void>((r) => { ready = r; }) }, resume: async () => {}, close: async () => {} }); } }); e = new BrowserEngine(); });
  afterEach(() => { vi.useRealTimers(); e.dispose(); vi.unstubAllGlobals(); vi.restoreAllMocks(); });
  const loads = () => FakeWorker.last.got.filter((m) => m.t === 'load');

  it('uses the singers that were chosen while the audio engine was starting', async () => { const p = e.load(src, opts); e.setSingers([singer('a', { mic: 2 }), singer('b', { source: 'none', mic: undefined })], null, { shared: true }); expect(loads()).toHaveLength(0); ready(); await p; expect(loads()).toHaveLength(1); expect(loads()[0]).toMatchObject({ shared: true, voices: [{ mic: 2 }, { mic: null }] }); });
  it('matches results to the singer, not to the colour', async () => { const p = e.load(src, opts); ready(); await p; const got = e.finish(); const id = (FakeWorker.last.got.at(-1) as { id: number }).id; FakeWorker.last.say({ t: 'finished', id, results: [{ who: singerKey(singer('a')), score: {} as never }, { who: 'b|gone|', score: {} as never }] }); expect((await got).map((x) => x.singer.part)).toEqual(['a']); });
  it('gives up on scores when the analysis module does not answer', async () => { vi.useFakeTimers(); let done: unknown; void e.finish().then((r) => { done = r; }); await vi.advanceTimersByTimeAsync(4900); expect(done).toBeUndefined(); await vi.advanceTimersByTimeAsync(200); expect(done).toEqual([]); });
  it('does not wait at all when the analysis module could not load', async () => { let done: unknown; void e.finish().then((r) => { done = r; }); FakeWorker.last.onerror!({ message: 'chunk' }); await settle(); expect(done).toEqual([]); expect(await e.finish()).toEqual([]); });
});
