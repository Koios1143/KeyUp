import clap from './emoji/clap.webp';
import clapStill from './emoji/clap-still.webp';
import cry from './emoji/cry.webp';
import cryStill from './emoji/cry-still.webp';
import fire from './emoji/fire.webp';
import fireStill from './emoji/fire-still.webp';
import heart from './emoji/heart.webp';
import heartStill from './emoji/heart-still.webp';
import laugh from './emoji/laugh.webp';
import laughStill from './emoji/laugh-still.webp';
import party from './emoji/party.webp';
import partyStill from './emoji/party-still.webp';

/**
 * The emoji field of the `reaction` message sends these codes (the server limits it to 8
 * characters). `src` is animated, `still` is static.
 */
export const REACTIONS = {
  clap: { char: '👏', src: clap, still: clapStill },
  fire: { char: '🔥', src: fire, still: fireStill },
  heart: { char: '❤️', src: heart, still: heartStill },
  laugh: { char: '😂', src: laugh, still: laughStill },
  party: { char: '🎉', src: party, still: partyStill },
  cry: { char: '😭', src: cry, still: cryStill },
} as const;
export type ReactionId = keyof typeof REACTIONS;
export const REACTION_IDS = Object.keys(REACTIONS) as ReactionId[];
/** Codes sent by phones on version 0.1 */
const OLD: Record<string, ReactionId> = { like: 'clap', rock: 'fire', star: 'party' };
export const reactionOf = (x: string): ReactionId | null =>
  Object.hasOwn(REACTIONS, x) ? (x as ReactionId) : Object.hasOwn(OLD, x) ? OLD[x] : null;
