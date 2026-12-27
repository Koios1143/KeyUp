import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';
import { permissions } from './permissions';

/** 目前房間裡這台裝置能做什麼。規則由伺服器放在 `Room.party`，設定改變時會跟著更新。 */
class Party {
  can = $derived(permissions(room.room, room.memberId));
  /** 有地方可以播放：主畫面或歌手的裝置開著舞台，或由主機直接輸出聲音。 */
  stage = $derived(
    !!room.room?.members.some((m) => m.connected && (m.kind === 'stage' || m.kind === 'singer')) ||
      !!session.info?.native_audio,
  );
}
export const party = new Party();
