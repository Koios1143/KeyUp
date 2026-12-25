import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';

type Rule = 'can_once' | 'can_import';
const party = () => room.room?.party;
/** 舊版伺服器沒有「點一次」的規則，當時算在匯入裡。 */
const level = (rule: Rule) => party()?.[rule] ?? party()?.can_import;
const allows = (rule: Rule) => { const l = level(rule); return !!session.me && (session.isOwner || l === 'everyone' || (l !== 'owner' && !session.isGuest)); };
/** 能不能匯入到曲庫。不能的人加的歌唱完後都會刪除。 */
export const canKeep = () => allows('can_import');
/** 這個人能不能加新歌，至少點一次。不能的人不顯示匯入的連結；直接輸入網址時由匯入頁說明原因。 */
export const canImport = () => allows('can_once') || canKeep();
/** 已經確定擁有者沒有開放。還沒連上房間時不知道，不下結論。 */
export const importClosed = () => !!party() && !!session.me && !canImport();
