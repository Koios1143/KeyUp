import { t } from '@/lib/i18n';
import { session } from './session.svelte';
import { toast } from './toast.svelte';

/** 桌面程式的更新狀態。欄位與 apps/desktop/src-tauri/src/update.rs 的 `UpdateState` 相同。 */
export type Update = { /** 每天自動檢查 */ auto: boolean; /** false：只能到下載頁面 */ can_install: boolean } & (
  | { state: 'unknown' | 'checking' | 'latest' }
  | { state: 'available' | 'installing'; version: string }
  | { state: 'downloading'; version: string; done: number; total: number | null }
  | { state: 'failed'; offline: boolean });
type Desktop = { window: string; showOptions?: () => void; set: (patch: { check_updates: boolean }) => Promise<void>; update?: { state: () => Promise<Update>; check: () => Promise<Update>; install: () => Promise<void>; page: () => Promise<void> } };
/** 只有在桌面程式的視窗裡才有。 */
export const desktop = (globalThis as { karaDesktop?: Desktop }).karaDesktop;

class Updates {
  now = $state.raw<Update | null>(null);
  #told = ''; #timer: ReturnType<typeof setTimeout> | undefined;
  /** 有新版本，而且這個人可以更新。 */
  get waiting() { return session.isOwner && this.now?.state === 'available' ? this.now.version : null; }
  /** 讀取目前的狀態。下載與檢查期間每半秒讀一次，其餘時間每五分鐘一次。 */
  async read() {
    clearTimeout(this.#timer);
    try { this.now = await desktop!.update!.state(); } catch (e) { console.warn('[update]', e); }
    const s = this.now?.state;
    this.#timer = setTimeout(() => void this.read(), s === 'checking' || s === 'downloading' || s === 'installing' ? 500 : 300_000);
  }
  async check() { const p = desktop!.update!.check(); void this.read(); await p; await this.read(); }
  async install() {
    const p = desktop!.update!.install(); setTimeout(() => void this.read(), 50);
    try { await p; } catch (e) { toast(t(e === 'busy' ? 'settings.update.busy' : e === 'manual' ? 'settings.update.manual' : 'settings.update.failed'), 'bad'); }
    await this.read();
  }
  async auto(on: boolean) { await desktop!.set({ check_updates: on }); await this.read(); if (on) void this.check(); }
  /** 主視窗開著時留意新版本。每個版本只通知一次，正在唱歌的舞台上不通知。 */
  watch(o: { path: () => string; go: (p: string) => void }) {
    if (!desktop?.update || desktop.window !== 'main') return;
    if (!this.now) { this.now = { auto: true, can_install: false, state: 'unknown' }; void this.read(); setTimeout(() => void this.read(), 40_000); }
    const v = this.waiting, p = o.path();
    if (!v || v === this.#told || p.startsWith('/stage') || p.startsWith('/settings')) return;
    this.#told = v; toast(t('settings.update.found', { v }), 'info', { label: t('settings.update.view'), run: () => o.go('/settings/about?f=version') });
  }
}
export const updates = new Updates();
