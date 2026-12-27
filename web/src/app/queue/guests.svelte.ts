import { api, ApiFail, type Profile } from '@/lib/api';
import { t } from '@/lib/i18n';
import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';
import { toast } from '@/lib/state/toast.svelte';

/** 在主機上替現場的人加入的訪客：沒有自己的裝置與登入，只用來指定演唱者。 */
class Guests {
  list = $state.raw<Profile[]>([]);
  /** 能不能加入由伺服器決定，不能時畫面不顯示。 */ allowed = $state(false);
  busy = $state(false);
  has(id: string) {
    return this.allowed && this.list.some((p) => p.id === id);
  }
  /** 線上房間裡每個人都有自己的裝置，用不到；訪客不能替別人加入。 */
  async load() {
    if (!room.room?.is_local || session.isGuest) {
      this.allowed = false;
      this.list = [];
      return;
    }
    try {
      this.list = await api.guests();
      this.allowed = true;
    } catch {
      this.allowed = false;
    }
  }
  private async run(f: () => Promise<Profile>) {
    if (this.busy) return null;
    this.busy = true;
    try {
      return await f();
    } catch (e) {
      const c = e instanceof ApiFail ? e.code : 'internal';
      toast(c === 'conflict' ? t('queue.guest_full') : t(`error.${c}`), 'bad');
      return null;
    } finally {
      this.busy = false;
    }
  }
  async add() {
    const p = await this.run(() => api.addGuest());
    if (p) this.list = [p, ...this.list];
    return p;
  }
  async rename(id: string, name: string) {
    const p = await this.run(() => api.renameGuest(id, name));
    if (p) this.list = this.list.map((x) => (x.id === id ? p : x));
    return !!p;
  }
}
export const guests = new Guests();
