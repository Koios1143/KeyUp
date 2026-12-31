import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Take } from '@/lib/api/types/Take';
import { cut, TakePlayer } from './player';
import { defaults } from './settings';

const make = (length: number, numberOfChannels: number, sampleRate: number) => {
  const d = Array.from({ length: numberOfChannels }, () => new Float32Array(length));
  return {
    length,
    numberOfChannels,
    sampleRate,
    duration: length / sampleRate,
    getChannelData: (k: number) => d[k],
    copyToChannel: (x: Float32Array, k: number) => d[k].set(x),
  } as unknown as AudioBuffer;
};
describe('voices of a relay', () => {
  const b = make(60_000, 1, 1000);
  b.getChannelData(0).forEach((_, i, a) => {
    a[i] = i;
  });
  it('keep only what is heard, at the right place', () => {
    const p = cut(
      b,
      [
        [10_000, 14_000],
        [40_000, 42_000],
      ],
      1,
      make,
    );
    expect(p.map((x) => [x.at, x.buffer.length])).toEqual([
      [9.85, 4300],
      [39.85, 2300],
    ]);
    expect(p[1].buffer.getChannelData(0)[0]).toBe(39_850);
  });
  it('use the time of the recording at another speed', () =>
    expect(cut(b, [[20_000, 22_000]], 2, make)[0].at).toBeCloseTo(9.85));
  it('stay whole without windows or when almost everything is heard', () => {
    expect(cut(b, [], 1, make)[0].buffer).toBe(b);
    expect(cut(b, [[0, 59_000]], 1, make)[0].buffer).toBe(b);
  });
  it('stop at the end of the file', () =>
    expect(
      cut(
        b,
        [
          [59_000, 70_000],
          [80_000, 81_000],
        ],
        1,
        make,
      ).map((x) => x.buffer.length),
    ).toEqual([1150]));
});

describe('a browser that wants a press before it makes sound', () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });
  it('goes back to not playing, and the next press starts it', async () => {
    vi.useFakeTimers();
    let pressed = false;
    const node = (): object => ({ connect: (x: object) => x, gain: { value: 1 } }),
      audioSession = { type: 'auto' };
    vi.stubGlobal(
      'AudioContext',
      class {
        state = 'suspended';
        destination = node();
        createGain = node;
        createDynamicsCompressor = () => ({
          ...node(),
          ...Object.fromEntries(
            ['threshold', 'knee', 'ratio', 'attack', 'release'].map((k) => [k, { value: 0 }]),
          ),
        });
        resume = () => {
          if (!pressed) return new Promise(() => {});
          this.state = 'running';
          return Promise.resolve();
        };
        suspend = () => Promise.resolve();
        close = () => Promise.resolve();
      },
    );
    vi.stubGlobal('navigator', { audioSession });
    vi.stubGlobal('matchMedia', () => ({ matches: true }));
    vi.stubGlobal('fetch', () => new Promise(() => {}));
    const take = { voices: [], performances: [], fill: [] } as unknown as Take,
      player = new TakePlayer(take, 'a', defaults(take, 'song'));
    player.play();
    expect([player.state.waiting, audioSession.type]).toEqual([true, 'playback']);
    await vi.advanceTimersByTimeAsync(3000);
    expect([player.state.waiting, player.state.playing]).toEqual([false, false]);
    expect(audioSession.type).toBe('auto');
    pressed = true;
    player.play();
    await vi.advanceTimersByTimeAsync(3000);
    expect([player.state.waiting, audioSession.type]).toEqual([true, 'playback']);
    player.dispose();
    expect(audioSession.type).toBe('auto');
  });
});
