import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';

const level = () => room.room?.party?.can_import;
/** 這個人能不能匯入。不能的人不顯示匯入的連結；直接輸入網址時由匯入頁說明原因。 */
export const canImport = () => !!session.me && (session.isOwner || level() === 'everyone' || (level() !== 'owner' && !session.isGuest));
/** 已經確定擁有者沒有開放。還沒連上房間時不知道，不下結論。 */
export const importClosed = () => !!level() && !!session.me && !canImport();
