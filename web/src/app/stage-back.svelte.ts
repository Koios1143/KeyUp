/** 自動回到舞台：這台電腦離開舞台去選歌後，點完歌或一陣子沒有操作就回去。設定只存在這台裝置。 */
import { t } from '@/lib/i18n';
import { room } from '@/lib/state/room.svelte';
import { toast } from '@/lib/state/toast.svelte';
import { stageOn } from '@/pages/remote/start';

const KEY = 'kara_stage_back', IDLE_MS = 30_000, WARN_MS = 5000, WIDE = 760;
/** 只有這些頁面會自動離開。匯入、編輯與設定可能有還沒存的內容。 */
const LEAVES = /^\/($|remote$|room$|playlists(\/|$)|songs\/[^/]+(\/ranking)?$)/;
const read = () => { try { return localStorage.getItem(KEY) === '1'; } catch { return false; } };

class StageBack {
  on = $state(read());
  set(on: boolean) { this.on = on; try { localStorage.setItem(KEY, on ? '1' : '0'); } catch { /* 私密瀏覽 */ } }
  /** 房間裡有歌可以唱，而且沒有別的舞台開著。手機只當遙控。 */
  ready(path: string, wide = innerWidth >= WIDE) { const r = room.room; return this.on && wide && room.online && !!r && !stageOn(r) && !!(r.current || r.queue.length) && LEAVES.test(path) && r.members.find((m) => m.id === room.memberId)?.kind !== 'viewer'; }
  watch(o: { path: () => string; go: (p: string) => void }) {
    if (!this.on) return; let last = performance.now(), warned = false;
    const move = () => { last = performance.now(); warned = false; }, EVENTS = ['pointermove', 'pointerdown', 'keydown', 'wheel', 'touchstart'] as const;
    const id = setInterval(() => {
      if (document.hidden || document.querySelector('dialog[open]') || !this.ready(o.path())) { move(); return; } const still = performance.now() - last;
      if (still >= IDLE_MS) { move(); o.go('/stage'); } else if (still >= IDLE_MS - WARN_MS && !warned) { warned = true; toast(t('common.stage_soon', { n: WARN_MS / 1000 }), 'info', { label: t('common.stay'), run: move }); }
    }, 500);
    for (const e of EVENTS) addEventListener(e, move, { passive: true, capture: true });
    return () => { clearInterval(id); for (const e of EVENTS) removeEventListener(e, move, { capture: true }); };
  }
}
export const stageBack = new StageBack();
