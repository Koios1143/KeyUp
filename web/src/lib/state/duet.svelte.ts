import { api, type ModelInfo } from '@/lib/api';

/** 能把對唱的兩個人分開的模型。選用，裝不裝都能匯入。訪客讀不到清單，就不提議下載。 */
class DuetModels {
  private list = $state.raw<ModelInfo[]>([]);
  private users = 0;
  private timer: ReturnType<typeof setTimeout> | undefined;
  find(id: string | null | undefined): ModelInfo | null {
    return this.list.find((m) => m.id === id) ?? null;
  }
  /** 畫面顯示期間持續更新，下載時比較頻繁。回傳停止函式。 */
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
      /* 沒有權限或沒有連線 */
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
