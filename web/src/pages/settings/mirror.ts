import type { AudioSettings } from '@/lib/api';
import { fullFx } from '@/lib/ui/voice-fx/fx';
import { defaultMic, loadMics, saveMics } from '@/stage/engine/mics';
const web = (id: string) => (id === 'default' ? '' : id);
/** 瀏覽器引擎從這台裝置的 localStorage 讀麥克風設定，所以在這台裝置改音訊設定時同步一份。 */
export function mirror(a: AudioSettings) {
  const old = loadMics(),
    mics = a.mics.filter((m) => m.enabled);
  saveMics({
    ...old,
    mics: mics.map((m) => ({
      ...(old.mics.find((x) => x.deviceId === web(m.device_id) && x.channel === m.channel) ??
        defaultMic()),
      deviceId: web(m.device_id),
      label: m.label,
      channel: m.channel,
      gainDb: m.gain_db,
      fx: fullFx(m.fx),
    })),
    monitor: a.monitor,
    cancelBleed: a.cancel_bleed,
    roundTripMs: a.round_trip_ms ?? null,
  });
}
