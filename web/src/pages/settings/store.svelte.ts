import { api, ApiFail, type AppSettings, type ErrorCode } from '@/lib/api';
import { t } from '@/lib/i18n';
import { session } from '@/lib/state/session.svelte';
import { toast } from '@/lib/state/toast.svelte';
import { apply, inverse, type Patch } from './patch';

export type SettingsPatch = Patch<AppSettings>;
type Opts = {
  /** 顯示這段文字並附上「復原」 */ undo?: string;
  /** 依錯誤代碼換成更具體的說明 */ errors?: Partial<Record<ErrorCode, string>>;
};
export const errorText = (e: unknown, map: Opts['errors'] = {}) => {
  const code = e instanceof ApiFail ? e.code : 'internal';
  return map[code] ?? t(`error.${code}`);
};

/** 伺服器設定。先更新畫面再送出；失敗就還原並說明原因。 */
class Store {
  s = $state.raw<AppSettings | null>(null);
  error = $state<string | null>(null);
  private chain: Promise<unknown> = Promise.resolve();
  private pending = 0;
  async load() {
    this.error = null;
    try {
      this.s = await api.settings();
    } catch (e) {
      this.error = errorText(e);
    }
  }
  /** 等進行中的儲存完成。 */
  settled = () => this.chain;
  /** 回傳是否成功。 */
  save(p: SettingsPatch, o: Opts = {}): Promise<boolean> {
    if (!this.s) return Promise.resolve(false);
    const before = inverse(this.s, p);
    this.s = apply(this.s, p);
    this.pending++;
    const job = this.chain.then(async () => {
      try {
        const r = await api.patchSettings(p);
        if (this.pending === 1) this.s = r;
        if (o.undo)
          toast(o.undo, 'info', { label: t('settings.undo'), run: () => void this.save(before) });
        if (p.features || p.network || p.audio?.engine || p.scenario)
          setTimeout(() => void session.reload(), 500);
        return true;
      } catch (e) {
        if (this.s) this.s = apply(this.s, before);
        toast(t('settings.save_failed', { e: errorText(e, o.errors) }), 'bad');
        return false;
      } finally {
        this.pending--;
      }
    });
    this.chain = job;
    return job;
  }
}
export const store = new Store();
