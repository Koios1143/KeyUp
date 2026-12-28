/**
 * Return to the stage automatically: after this computer leaves the stage to pick songs, it goes
 * back when someone requests a song or after a period of inactivity. The setting is stored only on
 * this device.
 */
import { t } from '@/lib/i18n';
import { room } from '@/lib/state/room.svelte';
import { toast } from '@/lib/state/toast.svelte';
import { stageOn } from '@/pages/remote/start';

const KEY = 'kara_stage_back',
  LEAVE = 'kara_stage_leave',
  IDLE_MS = 30_000,
  WARN_MS = 5000,
  WIDE = 760;
/**
 * If it still cannot go back this long after a request (a dialog is open, or another page is
 * showing), give up.
 */
const LATE_MS = 60_000;
/** Only these pages are left automatically. The editor and settings may hold unsaved changes. */
const LEAVES = /^\/($|remote$|room$|me$|queue$|import$|playlists(\/|$)|songs\/[^/]+(\/ranking)?$)/;
/** A half-typed URL or lyrics on the import page must not be lost. */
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
    /* Private browsing */
  }
};
const desktop = 'karaDesktop' in globalThis;
/** What to do with the song the host is playing when leaving the stage. */
export type OnLeave = 'ask' | 'pause' | 'keep';
const leaveOf = (v: string | null): OnLeave => (v === 'pause' || v === 'keep' ? v : 'ask');

class StageBack {
  /**
   * The computer running the desktop app is usually the one connected to the TV or speakers, so
   * this is on if never set.
   */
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
  /** The room has a song to sing and no other stage is open. A phone only acts as a remote. */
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
    /** The last time someone actually interacted. */
    let used = last;
    /** Songs already seen; null until connected. */
    let known: Set<string> | null = null,
      quiet = true;
    /**
     * A song was requested while nothing was playing: the latest time to wait until, and when the
     * countdown ends.
     */
    let due = 0,
      going = 0;
    /**
     * The user chose to stay here: requests do not take them back until the stage is next opened.
     */
    let stayed = false;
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
        // Go back right away when nobody is using this computer, so the beginning is not missed; if
        // someone is using it, say so first.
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
