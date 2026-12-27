/** 自動回到舞台：這台電腦離開舞台去選歌後，有人點歌或一陣子沒有操作就回去。設定只存在這台裝置。 */
import { t } from '@/lib/i18n';
import { room } from '@/lib/state/room.svelte';
import { toast } from '@/lib/state/toast.svelte';
import { stageOn } from '@/pages/remote/start';

const KEY = 'kara_stage_back',
  LEAVE = 'kara_stage_leave',
  IDLE_MS = 30_000,
  WARN_MS = 5000,
  WIDE = 760;
/** 點歌之後這麼久還回不去（開著對話框、在別的頁面），就當作不用了。 */
const LATE_MS = 60_000;
/** 只有這些頁面會自動離開。編輯與設定可能有還沒存的內容。 */
const LEAVES = /^\/($|remote$|room$|me$|queue$|import$|playlists(\/|$)|songs\/[^/]+(\/ranking)?$)/;
/** 匯入頁打到一半的網址或歌詞不能丟掉。 */
const typing = (path: string) =>
  path === '/import' &&
  [
    ...(document.querySelectorAll?.<HTMLInputElement>(
      'input:is([type=text], [type=url], [type=search], :not([type])), textarea',
    ) ?? []),
  ].some((x) => x.value.trim());
const load = (k: string) => {
  try {
    return localStorage.getItem(k);
  } catch {
    return null;
  }
};
const save = (k: string, v: string) => {
  try {
    localStorage.setItem(k, v);
  } catch {
    /* 私密瀏覽 */
  }
};
const desktop = 'karaDesktop' in globalThis;
/** 離開舞台時，主機正在播的歌怎麼辦。 */
export type OnLeave = 'ask' | 'pause' | 'keep';
const leaveOf = (v: string | null): OnLeave => (v === 'pause' || v === 'keep' ? v : 'ask');

class StageBack {
  /** 桌面程式通常就是接著電視或喇叭的那台，沒有設定過時開啟。 */
  on = $state(load(KEY) === '1' || (desktop && load(KEY) === null));
  leave = $state(leaveOf(load(LEAVE)));
  set(on: boolean) {
    this.on = on;
    save(KEY, on ? '1' : '0');
  }
  setLeave(v: OnLeave) {
    this.leave = v;
    save(LEAVE, v);
  }
  /** 房間裡有歌可以唱，而且沒有別的舞台開著。手機只當遙控。 */
  ready(path: string, wide = innerWidth >= WIDE) {
    const r = room.room;
    return (
      this.on &&
      wide &&
      room.online &&
      !!r &&
      !stageOn(r) &&
      !!(r.current || r.queue.length) &&
      LEAVES.test(path) &&
      !typing(path) &&
      r.members.find((m) => m.id === room.memberId)?.kind !== 'viewer'
    );
  }
  watch(o: { path: () => string; go: (p: string) => void }) {
    if (!this.on) return;
    let last = performance.now(),
      warned = false;
    /** 最後一次真的有人操作。 */ let used = last;
    /** 已經看過的歌；還沒連上時是 null。 */ let known: Set<string> | null = null,
      quiet = true;
    /** 有人在沒有歌播放時點了歌：最晚等到什麼時候、倒數到什麼時候。 */ let due = 0,
      going = 0;
    /** 使用者選了留在這裡：到下次開舞台之前，點歌不再帶他回去。 */ let stayed = false;
    const move = () => {
        last = performance.now();
        warned = false;
      },
      EVENTS = ['pointermove', 'pointerdown', 'keydown', 'wheel', 'touchstart'] as const,
      touch = () => {
        used = performance.now();
        move();
      };
    const enter = () => {
        due = going = 0;
        move();
        o.go('/stage');
      },
      warn = () =>
        toast(t('common.stage_soon', { n: WARN_MS / 1000 }), 'info', {
          label: t('common.stay'),
          run: () => {
            stayed = true;
            due = going = 0;
            move();
          },
        });
    const look = (now: number) => {
      const r = room.room;
      if (!r) {
        due = going = 0;
        return;
      }
      const ids = [...(r.current ? [r.current.id] : []), ...r.queue.map((x) => x.id)];
      if (o.path() === '/stage' || stageOn(r)) {
        stayed = false;
        due = going = 0;
      } else if (known && quiet && !stayed && ids.some((x) => !known!.has(x))) due = now + LATE_MS;
      known = new Set(ids);
      quiet = !(r.phase === 'singing' && r.transport?.playing);
      if (due && (now > due || !ids.length)) due = going = 0;
    };
    const id = setInterval(() => {
      const now = performance.now();
      look(now);
      const open = !!document.querySelector('dialog[open]') || !this.ready(o.path());
      if (due && !open) {
        // 沒有人在用這台電腦時馬上回去，才不會錯過開頭；正在操作的話先說一聲。
        if (going ? now >= going : document.hidden || now - used >= WARN_MS) enter();
        else if (!going) {
          going = now + WARN_MS;
          warn();
        }
        return;
      }
      going = 0;
      if (document.hidden || open) {
        move();
        return;
      }
      const still = now - last;
      if (still >= IDLE_MS) enter();
      else if (still >= IDLE_MS - WARN_MS && !warned) {
        warned = true;
        warn();
      }
    }, 500);
    for (const e of EVENTS) addEventListener(e, touch, { passive: true, capture: true });
    return () => {
      clearInterval(id);
      for (const e of EVENTS) removeEventListener(e, touch, { capture: true });
    };
  }
}
export const stageBack = new StageBack();
