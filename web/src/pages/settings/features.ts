import type { Features } from '@/lib/api';

export const FEATURES: (keyof Features)[] = [
  'microphone',
  'phone_mic',
  'scoring',
  'video',
  'phone_remote',
  'online_rooms',
  'online_import',
  'accounts',
  'approve_accounts',
  'guests',
  'recording',
  'public_api',
];
/** 畫面上是「單房間模式」，和存檔的 `online_rooms` 相反。 */
export const flipped = (f: keyof Features) => f === 'online_rooms';
