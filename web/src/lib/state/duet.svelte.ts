import { api, type ModelInfo } from '@/lib/api';

/**
 * The model that can separate the two singers of a duet. Optional; importing works with or without
 * it. Guests cannot read the list, so no download is suggested to them.
 */
class DuetModels {
  private list = $state.raw<ModelInfo[]>([]);
  private users = 0;
  private timer: ReturnType<typeof setTimeout> | undefined;
  find(id: string | null | undefined): ModelInfo | null {
    return this.list.find((m) => m.id === id) ?? null;
  }
  /**
   * Keep updating while the view is shown, more often during a download. Returns a stop function.
   */
  watch(): () => void {
    if (this.users++ === 0) void this.read();
    return () => {
      if (--this.users === 0) clearTimeout(this.timer);
    };
  }
  private async read() {
    clearTimeout(this.timer);
    try {
      this.list = await api.models();
    } catch {
      /* No permission or no connection */
    }
    if (this.users)
      this.timer = setTimeout(
        () => void this.read(),
        this.list.some((m) => m.state === 'downloading') ? 1500 : 10_000,
      );
  }
  async get(id: string) {
    const m = await api.downloadModel(id);
    this.list = this.list.map((x) => (x.id === id ? m : x));
    void this.read();
  }
}
export const duetModels = new DuetModels();
