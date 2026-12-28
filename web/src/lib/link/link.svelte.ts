import { ApiFail, link as calls, type ErrorCode, type LinkStatus } from '@/lib/api';
import { session } from '@/lib/state/session.svelte';

/**
 * State of the invite link, shared by the room page and the settings page. Read only while a view
 * is showing it.
 */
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
    // The room's QR code uses the URL in the server info.
    if ((s.url ?? null) !== (session.info?.link ?? null) || s.url !== url) void session.reload();
  }
  async read() {
    try {
      this.take(await calls.status());
    } catch {
      /* Read on the next round */
    }
  }
  /** Check progress every second while still preparing. */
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
