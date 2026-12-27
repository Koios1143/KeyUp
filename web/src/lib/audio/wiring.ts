import type { AppSettings, AudioSettings, Features, MicWiring, MonitorMode } from '@/lib/api/types';

/**
 * Options for how the microphones are wired. playback neither captures nor scores; on the server it
 * is expressed with feature switches.
 */
export type Wiring = MicWiring | 'playback';
export const WIRINGS: Wiring[] = ['direct', 'channels', 'mixed', 'room', 'playback'];
export type EffectsBy = 'amp' | 'keyup';

/** The current wiring; null if never chosen. */
export const wiringOf = (
  audio: Pick<AudioSettings, 'mic_wiring'>,
  features: Pick<Features, 'microphone'>,
): Wiring | null => (features.microphone ? (audio.mic_wiring ?? null) : 'playback');
/**
 * When the amplifier plays the singing directly, KeyUp does not play the dry voice: nothing at all
 * if the amplifier adds the effects, otherwise only reverb and echo.
 */
export const effectsBy = (monitor: MonitorMode): EffectsBy => (monitor === 'off' ? 'amp' : 'keyup');
export const monitorFor = (by: EffectsBy): MonitorMode => (by === 'amp' ? 'off' : 'hardware');

type Audio = Partial<Omit<AudioSettings, 'mics'>>;
/**
 * Settings applied at once when a wiring is chosen; they can still be adjusted individually
 * afterwards. Lists only the items to change.
 * `native`: played by the host. The browser's latency for playing the dry voice is too long, so it
 * plays effects only.
 */
export function wiringPatch(
  w: Wiring,
  s: { features: Pick<AppSettings['features'], 'microphone'> },
  native: boolean,
): { audio: Audio; features?: Partial<Features> } {
  if (w === 'playback')
    return { audio: { monitor: 'off' }, features: { microphone: false, scoring: false } };
  const monitor: MonitorMode = w === 'direct' ? (native ? 'software' : 'hardware') : 'off';
  // The capture path has changed, so the round-trip latency measured earlier is no longer accurate
  const audio: Audio = {
    mic_wiring: w,
    monitor,
    cancel_bleed: true,
    feedback_guard: null,
    round_trip_ms: null,
  };
  return s.features.microphone
    ? { audio }
    : { audio, features: { microphone: true, scoring: true } };
}
/** The settings this wiring makes use of. */
export const uses = (w: Wiring | null) => ({
  mic: w !== 'playback',
  monitor: w !== 'playback' && w !== 'room',
  effects: w === 'channels',
  shared: w === 'mixed' || w === 'room',
  amp: w !== null && w !== 'direct',
});
