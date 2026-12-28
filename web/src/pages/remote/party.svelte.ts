import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';
import { permissions } from './permissions';

/**
 * What this device can do in the current room. The server puts the rules in `Room.party`, and they
 * update when settings change.
 */
class Party {
  can = $derived(permissions(room.room, room.memberId));
  /**
   * There is somewhere to play: the main screen or a singer's device has the stage open, or the
   * host outputs the sound directly.
   */
  stage = $derived(
    !!room.room?.members.some((m) => m.connected && (m.kind === 'stage' || m.kind === 'singer')) ||
      !!session.info?.native_audio,
  );
}
export const party = new Party();
