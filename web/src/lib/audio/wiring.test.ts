import { describe, expect, it } from 'vitest';
import { effectsBy, monitorFor, uses, WIRINGS, wiringOf, wiringPatch, type Wiring } from './wiring';

const on = { features: { microphone: true } },
  off = { features: { microphone: false } };
describe('microphone wiring', () => {
  it('never plays the voices of an amplifier again by default', () => {
    for (const w of ['channels', 'mixed', 'room', 'playback'] as Wiring[])
      expect(wiringPatch(w, on, true).audio.monitor).toBe('off');
  });
  it('plays the voice of a microphone on this computer', () => {
    expect(wiringPatch('direct', on, true).audio.monitor).toBe('software');
    expect(wiringPatch('direct', on, false).audio.monitor).toBe('hardware');
  });
  it('cancels the music, lets the guard decide and drops the old delay', () => {
    for (const w of ['direct', 'channels', 'mixed', 'room'] as Wiring[])
      expect(wiringPatch(w, on, true)).toMatchObject({
        audio: { mic_wiring: w, cancel_bleed: true, feedback_guard: null, round_trip_ms: null },
      });
  });
  it('turns microphones off for playback only and on again afterwards', () => {
    expect(wiringPatch('playback', on, true).features).toEqual({
      microphone: false,
      scoring: false,
    });
    expect(wiringPatch('mixed', off, true).features).toEqual({ microphone: true, scoring: true });
    expect(wiringPatch('mixed', on, true).features).toBeUndefined();
  });
  it('reads back what was chosen', () => {
    expect(wiringOf({ mic_wiring: 'room' }, { microphone: true })).toBe('room');
    expect(wiringOf({ mic_wiring: 'room' }, { microphone: false })).toBe('playback');
    expect(wiringOf({ mic_wiring: null }, { microphone: true })).toBeNull();
    for (const by of ['amp', 'keyup'] as const) expect(effectsBy(monitorFor(by))).toBe(by);
    expect(WIRINGS.filter((w) => uses(w).shared)).toEqual(['mixed', 'room']);
  });
});
