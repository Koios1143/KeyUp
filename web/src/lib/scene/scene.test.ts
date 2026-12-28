import { expect, it } from 'vitest';
import type { SceneSettings } from '@/lib/api';
import { adjusted, diff, word, type Side } from './scene';

const base: SceneSettings = {
  start: 'songs',
  engine: 'auto',
  monitor: 'hardware',
  microphone: true,
  phone_remote: true,
  guests: true,
  approve_accounts: true,
  online_rooms: false,
  public_api: false,
  lan: true,
  https: 'self_signed',
  fair_queue: true,
  autoplay: true,
  show_result_ms: 12000,
};
const side = (native: boolean, p: Partial<SceneSettings> = {}): Side => ({
  native,
  settings: { ...base, ...p },
});
const friends = side(false, {
  engine: 'browser',
  start: 'room',
  monitor: 'software',
  online_rooms: true,
});

it('lists only what really differs', () => {
  expect(diff(side(true), side(true, { engine: 'native', max_per_person: null }))).toEqual([]);
  expect(diff(side(true), friends)).toEqual(['play', 'start', 'monitor', 'online_rooms']);
  // When it was already playing in the browser, no change of playback location happens.
  expect(diff(side(false), friends)).not.toContain('play');
});
it('leaves out monitoring when it has no effect', () => {
  expect(diff(side(true), friends, true)).not.toContain('monitor');
  expect(diff(side(true), side(true, { microphone: false, monitor: 'off' }))).toEqual([
    'microphone',
  ]);
});
it('says it in plain words', () => {
  expect(word('play', side(true))).toBe('這台電腦的喇叭');
  expect(word('play', friends)).toBe('每個人自己的裝置');
  expect(word('play', side(false))).toBe('打開舞台的裝置');
  expect(word('max_per_person', side(true))).toBe('不限');
  expect(word('max_per_person', side(true, { max_per_person: 3 }))).toBe('3 首');
  expect(word('show_result_ms', side(true, { show_result_ms: 8000 }))).toBe('8 秒');
  expect(word('online_rooms', friends)).toBe('有邀請連結才能進來');
});
it('adjusts where music plays', () => {
  expect(adjusted(friends, { engine: 'native' }).native).toBe(true);
  expect(adjusted(friends, { guests: false }).native).toBe(false);
});
