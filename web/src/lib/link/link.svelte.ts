import { ApiFail, link as calls, type ErrorCode, type LinkStatus } from '@/lib/api';
import { session } from '@/lib/state/session.svelte';

/** 邀請連結的狀態，房間頁與設定頁共用。有畫面在看時才讀取。 */
class Invite {
  s = $state.raw<LinkStatus | null>(null);
  error = $state<ErrorCode | null>(null);
  busy = $state(false);
  private viewers = 0;
  private timer?: ReturnType<typeof setTimeout>;
  private take(s: LinkStatus) {
    if (JSON.stringify(s) === JSON.stringify(this.s)) return;
    const url = this.s?.url;
    this.s = s;
    // 房間的 QR 碼用的是伺服器資訊裡的網址。
    if ((s.url ?? null) !== (session.info?.link ?? null) || s.url !== url) void session.reload();
  }
  async read() {
    try {
      this.take(await calls.status());
    } catch {
      /* 下一次再讀 */
    }
  }
  /** 還在準備時每秒看一次進度。 */
  private next = () => {
    clearTimeout(this.timer);
    if (!this.viewers) return;
    const soon = this.s?.state === 'starting' || this.s?.state === 'downloading';
    this.timer = setTimeout(
      async () => {
        if (!document.hidden) await this.read();
        this.next();
      },
      soon ? 1000 : 8000,
    );
  };
  watch() {
    this.viewers++;
    void this.read().then(this.next);
    return () => {
      if (!--this.viewers) clearTimeout(this.timer);
    };
  }
  async start(download = false) {
    if (this.busy) return;
    this.busy = true;
    this.error = null;
    try {
      this.take(await calls.start(download));
    } catch (e) {
      this.error = e instanceof ApiFail ? e.code : 'internal';
    }
    this.busy = false;
    this.next();
  }
  async stop() {
    this.busy = true;
    try {
      await calls.stop();
      await this.read();
    } catch (e) {
      this.error = e instanceof ApiFail ? e.code : 'internal';
    }
    this.busy = false;
  }
}
export const invite = new Invite();
