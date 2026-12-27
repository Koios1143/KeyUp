import { Globe, MicVocal, PartyPopper, Server, Sofa } from '@lucide/svelte';
import type { Scenario, SceneSettings } from '@/lib/api';
import { t, type Key } from '@/lib/i18n';

export const SCENES: Scenario[] = ['personal', 'console', 'party', 'friends', 'server'];
export const ICON: Record<Scenario, typeof Sofa> = {
  personal: MicVocal,
  console: Sofa,
  party: PartyPopper,
  friends: Globe,
  server: Server,
};

/** 切換前後的其中一邊。`native` 是由主機播放。 */
export type Side = { native: boolean; settings: SceneSettings };
/** 畫面上的一列。播放引擎換成「從哪裡播放」，其餘與 `SceneSettings` 同名。 */
export type Item = 'play' | Exclude<keyof SceneSettings, 'engine'>;
/** 依畫面順序，影響最大的在前面。 */
const ITEMS: Item[] = [
  'play',
  'start',
  'monitor',
  'online_rooms',
  'lan',
  'phone_remote',
  'https',
  'guests',
  'approve_accounts',
  'fair_queue',
  'max_per_person',
  'autoplay',
  'show_result_ms',
  'microphone',
  'public_api',
];
/** 目前情境沒有改過時，列出這幾項目前的樣子。 */
export const MAIN: Item[] = [
  'play',
  'start',
  'monitor',
  'online_rooms',
  'lan',
  'fair_queue',
  'max_per_person',
  'show_result_ms',
];
type Flag =
  | 'online_rooms'
  | 'lan'
  | 'phone_remote'
  | 'guests'
  | 'approve_accounts'
  | 'fair_queue'
  | 'autoplay'
  | 'microphone'
  | 'public_api';

/** 只列出真的不同的項目。`noMonitor`：聲音由擴大機處理，監聽設定不會有作用。 */
export function diff(a: Side, b: Side, noMonitor = false): Item[] {
  return ITEMS.filter((x) => {
    if (x === 'play') return a.native !== b.native;
    // 不用這台的麥克風時沒有東西可以監聽。
    if (x === 'monitor' && (noMonitor || !b.settings.microphone)) return false;
    return (a.settings[x] ?? null) !== (b.settings[x] ?? null);
  });
}
/** 換成使用者看得懂的說法。 */
export function word(x: Item, v: Side): string {
  const s = v.settings;
  switch (x) {
    case 'play':
      return t(`scene.play.${v.native ? 'here' : s.online_rooms ? 'each' : 'stage'}`);
    case 'start':
    case 'monitor':
    case 'https':
      return t(`scene.${x}.${s[x]}` as Key);
    case 'max_per_person':
      return s[x] ? t('settings.party.songs', { n: s[x] }) : t('settings.party.unlimited');
    case 'show_result_ms':
      return s[x]
        ? t('settings.party.seconds', { n: s[x] / 1000 })
        : t('settings.party.skip_result');
    default:
      return flag(x, s[x]);
  }
}
export const flag = (x: Flag, on: boolean) => t(`scene.${on ? 'on' : 'off'}.${x}`);
export const isFlag = (x: Item): x is Flag =>
  !['play', 'start', 'monitor', 'https', 'max_per_person', 'show_result_ms'].includes(x);
/** 套用調整後的樣子。 */
export const adjusted = (v: Side, e: Partial<SceneSettings>): Side => ({
  native: e.engine ? e.engine === 'native' : v.native,
  settings: { ...v.settings, ...e },
});
