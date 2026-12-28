/**
 * The three methods in the guide and the picture for each step. The pictures are captured from a
 * running KeyUp by scripts/help-shots.mjs, one set for each of the four languages.
 */
export const WAYS = ['link', 'own', 'wifi'] as const;
export type Way = (typeof WAYS)[number];
export type Pic = {
  id: 'create' | 'friends' | 'share' | 'join' | 'own' | 'lan';
  w: number;
  h: number;
};
const pic = (id: Pic['id']): Pic => ({ id, w: 720, h: 450 });
export const PICS: Record<Way, (Pic | null)[]> = {
  link: [pic('create'), pic('friends'), pic('share'), pic('join')],
  own: [null, pic('own'), pic('share')],
  wifi: [pic('lan'), null, pic('join')],
};
