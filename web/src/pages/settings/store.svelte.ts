import { api, ApiFail, type AppSettings, type ErrorCode } from '@/lib/api';
import { t } from '@/lib/i18n';
import { session } from '@/lib/state/session.svelte';
import { toast } from '@/lib/state/toast.svelte';
import { apply, inverse, type Patch } from './patch';

export type SettingsPatch = Patch<AppSettings>;
type Opts = {
  /** Show this text with an "Undo" action */
  undo?: string;
  /** Replace with a more specific explanation based on the error code */
  errors?: Partial<Record<ErrorCode, string>>;
};
export const errorText = (e: unknown, map: Opts['errors'] = {}) => {
  const code = e instanceof ApiFail ? e.code : 'internal';
  return map[code] ?? t(`error.${code}`);
};

/** Server settings. Update the screen first, then send; on failure revert and explain why. */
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
  /** Wait for in-progress saves to finish. */
  settled = () => this.chain;
  /** Returns whether it succeeded. */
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
