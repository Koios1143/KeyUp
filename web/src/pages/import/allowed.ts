import { t } from '@/lib/i18n';
import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';
import { longerThan } from './parse';

type Rule = 'can_once' | 'can_import';
const party = () => room.room?.party;
/** Older servers have no one-time request rule; it was included in importing then. */
const level = (rule: Rule) => party()?.[rule] ?? party()?.can_import;
const allows = (rule: Rule) => {
  const l = level(rule);
  return (
    !!session.me && (session.isOwner || l === 'everyone' || (l !== 'owner' && !session.isGuest))
  );
};
/**
 * Whether one may import into the library. Songs added by those who may not are all deleted after
 * they are sung.
 */
export const canKeep = () => allows('can_import');
/** Whether this person can request songs that are not in the library. */
export const canImport = () => allows('can_once') || canKeep();
/** Longest song in minutes this person can request or add; null is unlimited, or not known yet. */
export const lengthLimit = () => (session.isOwner ? null : (party()?.max_song_minutes ?? null));
/** The reason when over the length limit. The real decision is made by the server. */
export const tooLong = (ms: number | null | undefined) => {
  const n = lengthLimit();
  return n && longerThan(ms, n) ? t('import.too_long', { n }) : null;
};
/**
 * It is certain this person cannot manage the library, so the import page explains why. Before
 * connecting to the room it is not known, so draw no conclusion.
 */
export const importClosed = () => !!party() && !!session.me && !canKeep();
