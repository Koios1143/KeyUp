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

/** One side of a switch, before or after. `native` means played by the host. */
export type Side = { native: boolean; settings: SceneSettings };
/**
 * One row on screen. The playback engine becomes "where it plays"; the rest have the same names as
 * in `SceneSettings`.
 */
export type Item = 'play' | Exclude<keyof SceneSettings, 'engine'>;
/** In screen order, most impactful first. */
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
/** When the current scenario has not been changed, list how these items currently are. */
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

/**
 * List only items that really differ. `noMonitor`: the amplifier handles the sound, so monitor
 * settings have no effect.
 */
export function diff(a: Side, b: Side, noMonitor = false): Item[] {
  return ITEMS.filter((x) => {
    if (x === 'play') return a.native !== b.native;
    // With this computer's microphone unused there is nothing to monitor.
    if (x === 'monitor' && (noMonitor || !b.settings.microphone)) return false;
    return (a.settings[x] ?? null) !== (b.settings[x] ?? null);
  });
}
/** Turn into wording users understand. */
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
/** How it looks after applying the adjustments. */
export const adjusted = (v: Side, e: Partial<SceneSettings>): Side => ({
  native: e.engine ? e.engine === 'native' : v.native,
  settings: { ...v.settings, ...e },
});
