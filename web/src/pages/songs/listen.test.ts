import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Chart, Song } from '@/lib/api';
import { lineAt, sungLines } from './lines';

const made: FakeAudio[] = [];
class FakeAudio extends EventTarget {
  src = '';
  preload = '';
  currentTime = 0;
  paused = true;
  seeking = false;
  readyState = 4;
  constructor() {
    super();
    made.push(this);
  }
  play() {
    this.paused = false;
    return Promise.resolve();
  }
  pause() {
    this.paused = true;
  }
  load() {}
  removeAttribute() {
    this.src = '';
  }
}
const param = () => ({
  value: 0,
  cancelScheduledValues() {},
  setValueAtTime() {},
  linearRampToValueAtTime() {},
  exponentialRampToValueAtTime() {},
});
const node = () => {
  const n = {
    gain: param(),
    frequency: param(),
    type: '',
    connect: (x: unknown) => x,
    disconnect() {},
  };
  return n;
};
class FakeContext {
  state = 'running';
  currentTime = 0;
  destination = {};
  createGain = node;
  createBiquadFilter = node;
  createMediaElementSource = node;
  resume = () => Promise.resolve();
}
const song = (id: string) =>
  ({
    id,
    title: id,
    duration_ms: 200_000,
    preview_ms: 60_000,
    readiness: { playable: true },
    stems: { original: { path: 'a.flac' } },
  }) as unknown as Song;
async function setup(host = 'karaoke.local') {
  vi.resetModules();
  vi.stubGlobal('location', {
    hostname: host,
    pathname: '/',
    search: '',
    href: 'https://karaoke.local/',
  });
  const { room } = await import('@/lib/state/room.svelte'),
    { session } = await import('@/lib/state/session.svelte'),
    { rtc } = await import('@/lib/rtc'),
    { previewer } = await import('./preview.svelte'),
    { toasts } = await import('@/lib/state/toast.svelte');
  session.info = { native_audio: true } as never;
  room.room = {
    code: '1',
    is_local: true,
    members: [],
    queue: [],
    current: { id: 'q' },
    phase: 'singing',
    transport: { playing: true },
  } as never;
  return { previewer, rtc, toasts };
}
const last = () => made.at(-1)!,
  wait = () => vi.advanceTimersByTimeAsync(20);
beforeEach(() => {
  made.length = 0;
  vi.useFakeTimers();
  vi.stubGlobal('Audio', FakeAudio);
  vi.stubGlobal('AudioContext', FakeContext);
  vi.stubGlobal('document', { hidden: false });
  vi.stubGlobal('addEventListener', () => {});
  vi.stubGlobal('removeEventListener', () => {});
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it('another device may listen while someone sings, from the place that was picked', async () => {
  const { previewer } = await setup();
  expect(previewer.listen(song('a'), 195_000)).toBe(true);
  await wait();
  expect([previewer.heard, previewer.asked, last().paused]).toEqual(['a', 'a', false]);
  expect(last().src).toContain('#t=195');
  previewer.listen(song('a'), 30_000);
  expect([made.length, last().currentTime]).toEqual([1, 30]);
});
it('without a place it starts at the chorus', async () => {
  const { previewer } = await setup();
  previewer.listen(song('a'));
  await wait();
  expect(last().src).toContain('#t=60');
});
it('pausing keeps the place, also when the page is hidden and shown again', async () => {
  const { previewer } = await setup();
  previewer.listen(song('a'));
  await wait();
  last().currentTime = 75;
  previewer.pause();
  previewer.hush(true);
  previewer.hush(false);
  expect([last().paused, previewer.position()]).toEqual([true, 75_000]);
  previewer.listen(song('a'));
  expect([last().paused, last().currentTime, made.length]).toEqual([false, 75, 1]);
});
it('another song or leaving ends what was asked for', async () => {
  const { previewer } = await setup();
  previewer.listen(song('a'));
  await wait();
  previewer.play(song('b'));
  await wait();
  expect([previewer.asked, previewer.heard]).toEqual([null, 'b']);
  previewer.stop();
  expect(previewer.heard).toBeNull();
});
it('the host that is playing stays silent and says why', async () => {
  const { previewer, toasts } = await setup('localhost');
  expect(previewer.listen(song('a'))).toBe(false);
  expect([made.length, toasts.items.length]).toEqual([0, 1]);
});
it('an open microphone would pick it up', async () => {
  const { previewer, rtc, toasts } = await setup();
  rtc.mic = 'on';
  expect(previewer.listen(song('a'))).toBe(false);
  expect([made.length, toasts.items.length]).toEqual([0, 1]);
});
it('lyrics are in order, moved by the offset, without empty lines', () => {
  const line = (id: string, start_ms: number, text: string) => ({
      id,
      start_ms,
      background: false,
      tokens: [...text].map((x) => ({ text: x })),
    }),
    l = sungLines({
      offset_ms: -500,
      lines: [line('b', 9000, '二句'), line('a', 300, '一'), line('c', 5000, ' ')],
    } as unknown as Chart);
  expect(l.map((x) => [x.id, x.text, x.start_ms])).toEqual([
    ['a', '一', 0],
    ['b', '二句', 8500],
  ]);
  expect([lineAt(l, 7000), lineAt(l, 8100), lineAt([], 5)]).toEqual([0, 1, -1]);
});
