import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { TakeVoice } from '@/lib/api/types/TakeVoice';
import { DEFAULT_LEVELS, defaults, remember, restore, toMix } from './settings';

const voice = (performance_id: string, gain_db = 0): TakeVoice => ({ performance_id, meta: { rate: 1, keys: [{ at_ms: 0, key: 0 }] }, windows: [], gain_db }), take = { id: 't', voices: [voice('p', 6), voice('q')], fill: [] as [number, number][] };
const store = new Map<string, string>();
beforeEach(() => { store.clear(); vi.stubGlobal('localStorage', { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => store.set(k, v) }); });

describe('export choices', () => {
  it('start with the recommended levels', () => { const m = toMix(take, defaults(take), 'm4a'); expect(m).toMatchObject({ instrumental: 0.8, backing: 0.5, lead: 0, fill: false, format: 'm4a' }); expect(m.voices[0].gain).toBeCloseTo(1.995, 2); expect(m.voices[1]).toEqual({ performance_id: 'q', gain: 1, delay_ms: 0, fx: null }); });
  it('fill only when somebody was not recorded', () => expect(toMix({ ...take, fill: [[0, 5]] }, defaults(take), 'flac').fill).toBe(true));
  it('mute, move and change the effect of one singer', () => { const c = defaults(take); Object.assign(c.voices.p, { mute: true, delay: -120, fx: 'off' }); expect(toMix(take, c, 'm4a').voices[0]).toMatchObject({ gain: 0, delay_ms: -120, fx: { preset: 'off', reverb: 0 } }); });
  it('are kept: the look for every song, the voices for this take', () => { const c = defaults(take); c.look.lane = true; c.levels.lead = 0.3; c.voices.q.delay = 40; remember(take, c); expect(restore(take)).toEqual(c); const other = restore({ ...take, id: 'u' }); expect(other.look.lane).toBe(true); expect(other.voices.q.delay).toBe(0); });
  it('begin upright on a phone, until something else was chosen', () => { expect(restore(take, true).look.shape).toBe('tall'); remember(take, restore(take, false)); expect(restore(take, true).look.shape).toBe('wide'); });
  it('survive damaged data', () => { store.set('kara_export', '{"look":{"res":4000,"fps":"x"},"levels":{"lead":99}}'); store.set('kara_export_takes', '[{"id":"t","voices":{"p":{"delay":1e9,"fx":"nope"}}},5]'); const c = restore(take); expect(c.look.res).toBe(1080); expect(c.levels).toMatchObject({ ...DEFAULT_LEVELS, lead: 1.5 }); expect(c.voices.p).toMatchObject({ delay: 500, fx: 'same' }); store.set('kara_export', 'nonsense'); expect(restore(take).levels).toEqual(DEFAULT_LEVELS); });
  it('keep the last twenty takes', () => { for (let i = 0; i < 30; i++) { const c = defaults(take); c.voices.p.delay = 5; remember({ id: `t${i}` }, c); } expect(JSON.parse(store.get('kara_export_takes')!)).toHaveLength(20); });
});
