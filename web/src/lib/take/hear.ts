import type { Performance } from '@/lib/api/types';
import { session } from '@/lib/state/session.svelte';

/**
 * Only the singer, those who sang with them and the host owner can listen to a recording, the same
 * rule as the server.
 */
export const mayHear = (p: Pick<Performance, 'recording' | 'profile_id' | 'partners'>) => {
  const me = session.me?.profile.id;
  return (
    !!p.recording && !!me && (session.isOwner || p.profile_id === me || p.partners.includes(me))
  );
};
