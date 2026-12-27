import type { AppSettings, AudioSettings, Features, MicWiring, MonitorMode } from '@/lib/api/types';

/** 「麥克風怎麼接」的選項。playback 不收音也不評分，在伺服器上以功能開關表示。 */
export type Wiring = MicWiring | 'playback';
export const WIRINGS: Wiring[] = ['direct', 'channels', 'mixed', 'room', 'playback'];
export type EffectsBy = 'amp' | 'keyup';

/** 目前的接法；null 為還沒選過。 */
export const wiringOf = (
  audio: Pick<AudioSettings, 'mic_wiring'>,
  features: Pick<Features, 'microphone'>,
): Wiring | null => (features.microphone ? (audio.mic_wiring ?? null) : 'playback');
/** 歌聲由擴大機直接播出時，KeyUp 不播放原聲：由擴大機加效果就完全不播，否則只播放殘響與回音。 */
export const effectsBy = (monitor: MonitorMode): EffectsBy => (monitor === 'off' ? 'amp' : 'keyup');
export const monitorFor = (by: EffectsBy): MonitorMode => (by === 'amp' ? 'off' : 'hardware');

type Audio = Partial<Omit<AudioSettings, 'mics'>>;
/**
 * 選一種接法時一次套用的設定，之後仍可個別調整。只列出要改的項目。
 * `native`：由主機播放。瀏覽器播放原聲的延遲太長，只播放效果。
 */
export function wiringPatch(
  w: Wiring,
  s: { features: Pick<AppSettings['features'], 'microphone'> },
  native: boolean,
): { audio: Audio; features?: Partial<Features> } {
  if (w === 'playback')
    return { audio: { monitor: 'off' }, features: { microphone: false, scoring: false } };
  const monitor: MonitorMode = w === 'direct' ? (native ? 'software' : 'hardware') : 'off';
  // 收音的路徑換了，之前量到的來回延遲不再準確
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
/** 這種接法用得到的設定。 */
export const uses = (w: Wiring | null) => ({
  mic: w !== 'playback',
  monitor: w !== 'playback' && w !== 'room',
  effects: w === 'channels',
  shared: w === 'mixed' || w === 'room',
  amp: w !== null && w !== 'direct',
});
