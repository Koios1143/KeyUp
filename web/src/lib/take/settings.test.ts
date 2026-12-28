import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { TakeVoice } from '@/lib/api/types/TakeVoice';
import { cutOf } from './range';
import { DEFAULT_LEVELS, defaults, remember, restore, toMix } from './settings';

const voice = (performance_id: string, gain_db = 0): TakeVoice => ({
    performance_id,
    meta: { rate: 1, keys: [{ at_ms: 0, key: 0 }] },
    windows: [],
    gain_db,
  }),
  take = { id: 't', voices: [voice('p', 6), voice('q')], fill: [] as [number, number][] };
const store = new Map<string, string>();
beforeEach(() => {
  store.clear();
  vi.stubGlobal('localStorage', {
    getItem: (k: string) => store.get(k) ?? null,
    setItem: (k: string, v: string) => store.set(k, v),
  });
});

describe('export choices', () => {
  it('start with the recommended levels', () => {
    const m = toMix(take, defaults(take), 'm4a');
    expect(m).toMatchObject({
      instrumental: 0.8,
      backing: 0.5,
      lead: 0,
      fill: false,
      format: 'm4a',
    });
    expect(m.voices[0].gain).toBeCloseTo(1.995, 2);
    expect(m.voices[1]).toEqual({ performance_id: 'q', gain: 1, delay_ms: 0, fx: null });
  });
  it('fill only when somebody was not recorded', () =>
    expect(toMix({ ...take, fill: [[0, 5]] }, defaults(take), 'flac').fill).toBe(true));
  it('mute, move and change the effect of one singer', () => {
    const c = defaults(take);
    Object.assign(c.voices.p, { mute: true, delay: -120, fx: 'off' });
    expect(toMix(take, c, 'm4a').voices[0]).toMatchObject({
      gain: 0,
      delay_ms: -120,
      fx: { preset: 'off', reverb: 0 },
    });
  });
  it('are kept: the look for every song, the voices for this take', () => {
    const c = defaults(take);
    c.look.lane = true;
    c.levels.lead = 0.3;
    c.voices.q.delay = 40;
    remember(take, c);
    expect(restore(take)).toEqual(c);
    const other = restore({ ...take, id: 'u' });
    expect(other.look.lane).toBe(true);
    expect(other.voices.q.delay).toBe(0);
  });
  it('begin with the whole song, wide and with the results; a clip is upright without them', () => {
    expect(restore(take)).toMatchObject({
      kind: 'song',
      look: { shape: 'wide', end: true },
      ranges: {},
    });
    expect(defaults(take, 'clip').look).toMatchObject({ shape: 'tall', end: false });
    expect(defaults(take, 'sound').look.shape).toBe('wide');
  });
  it('keep the kind for every song and the range for this take', () => {
    const c = defaults(take, 'clip');
    c.forms = { ...c.forms, clip: { shape: 'square', end: true, place: 'middle' } };
    c.look = { ...c.look, ...c.forms.clip };
    c.ranges = { clip: [1000, 31_000], sound: null };
    c.fade = false;
    c.format = 'flac';
    remember(take, c);
    expect(restore(take)).toEqual(c);
    expect(restore({ ...take, id: 'u' })).toMatchObject({
      kind: 'clip',
      look: { shape: 'square' },
      ranges: {},
      fade: false,
      format: 'flac',
    });
  });
  it('ask the server for the range only where something is cut off', () => {
    const c = defaults(take),
      m = (a: number, b: number, fade = true) => toMix(take, c, 'm4a', cutOf([a, b], 60_000, fade));
    expect(m(5000, 35_000)).toMatchObject({
      start_ms: 5000,
      end_ms: 35_000,
      fade_in_ms: 400,
      fade_out_ms: 1200,
    });
    expect(m(5000, 35_000, false)).toMatchObject({ fade_in_ms: 0, fade_out_ms: 0 });
    expect(m(0, 30_000)).toMatchObject({ start_ms: null, end_ms: 30_000, fade_in_ms: 0 });
    expect(m(5000, 60_000)).toMatchObject({ start_ms: 5000, end_ms: null, fade_out_ms: 0 });
    expect(m(0, 60_000)).toMatchObject({ start_ms: null, end_ms: null });
  });
  it('survive damaged data', () => {
    store.set('kara_export', '{"look":{"res":4000,"fps":"x"},"levels":{"lead":99}}');
    store.set(
      'kara_export_takes',
      '[{"id":"t","voices":{"p":{"delay":1e9,"fx":"nope"}},"ranges":{"clip":[9,2],"song":[1,"x"],"sound":null}},5]',
    );
    const c = restore(take);
    expect(c.ranges).toEqual({ sound: null });
    expect(c.look.res).toBe(1080);
    expect(c.levels).toMatchObject({ ...DEFAULT_LEVELS, lead: 1.5 });
    expect(c.voices.p).toMatchObject({ delay: 500, fx: 'same' });
    store.set('kara_export', 'nonsense');
    expect(restore(take).levels).toEqual(DEFAULT_LEVELS);
  });
  it('keep the last twenty takes', () => {
    for (let i = 0; i < 30; i++) {
      const c = defaults(take);
      c.voices.p.delay = 5;
      remember({ id: `t${i}` }, c);
    }
    expect(JSON.parse(store.get('kara_export_takes')!)).toHaveLength(20);
  });
});
