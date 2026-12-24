import { HandMetal, Heart, Star, ThumbsUp } from '@lucide/svelte';
/** `reaction` 訊息的 emoji 欄位實際上送這些代號（伺服器限制 8 個字元）。舞台用同一份對照顯示圖示。 */
export const REACTIONS = { heart: Heart, like: ThumbsUp, rock: HandMetal, star: Star } as const;
export type ReactionId = keyof typeof REACTIONS;
export const isReaction = (x: string): x is ReactionId => Object.hasOwn(REACTIONS, x);
