import type { AppSettings, Features, Scenario } from '@/lib/api';
import type { SettingsPatch } from './store.svelte';

/** 與 kara-core `AppSettings::for_scenario` 相同。伺服器改變 scenario 時不會自動改其他欄位，所以由這裡一次送出。 */
export function preset(s: Scenario): SettingsPatch & { features: Features } {
  const console = s === 'console', server = s === 'server', shared = s !== 'personal';
  return {
    scenario: s,
    features: { microphone: !server, phone_mic: true, scoring: true, video: true, phone_remote: shared, online_rooms: server, online_import: true, accounts: true, approve_accounts: shared, guests: shared, recording: false, public_api: server },
    audio: { cancel_bleed: !server },
    network: { lan: shared, https: shared ? 'self_signed' : 'off' },
    party: { fair_queue: console },
  };
}
export const FEATURES: (keyof Features)[] = ['microphone', 'phone_mic', 'scoring', 'video', 'phone_remote', 'online_rooms', 'online_import', 'accounts', 'approve_accounts', 'guests', 'recording', 'public_api'];
/** 畫面上是「單房間模式」，和存檔的 `online_rooms` 相反。 */
export const flipped = (f: keyof Features) => f === 'online_rooms';
/** 情境會影響的項目，依畫面順序。 */
export const presetItems = (s: Scenario, now?: AppSettings) => {
  const p = preset(s);
  return [
    ...FEATURES.map((f) => ({ id: `f_${f}` as const, on: p.features[f] !== flipped(f), now: now && now.features[f] !== flipped(f) })),
    { id: 'lan' as const, on: !!p.network!.lan, now: now?.network.lan }, { id: 'https' as const, on: p.network!.https !== 'off', now: now && now.network.https !== 'off' },
    { id: 'fair_queue' as const, on: !!p.party!.fair_queue, now: now?.party.fair_queue }, { id: 'bleed' as const, on: !!p.audio!.cancel_bleed, now: now?.audio.cancel_bleed },
  ];
};
