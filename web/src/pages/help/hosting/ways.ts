/** 教學的三種方式與每一步的圖。圖由 scripts/help-shots.mjs 從執行中的 KeyUp 截取，四種語言各一份。 */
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
