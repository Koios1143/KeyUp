import type { Performance } from '@/lib/api/types';
import { session } from '@/lib/state/session.svelte';

/** 錄音只有本人、一起唱的人和主機擁有者能聽，和伺服器的規則相同。 */
export const mayHear = (p: Pick<Performance, 'recording' | 'profile_id' | 'partners'>) => {
  const me = session.me?.profile.id;
  return (
    !!p.recording && !!me && (session.isOwner || p.profile_id === me || p.partners.includes(me))
  );
};
