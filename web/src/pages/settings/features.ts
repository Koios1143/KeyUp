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
/** The screen shows this as "single room mode", the opposite of the stored `online_rooms`. */
export const flipped = (f: keyof Features) => f === 'online_rooms';
