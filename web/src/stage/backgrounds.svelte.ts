import { api, type Backgrounds } from '@/lib/api';
import { socket } from '@/lib/state/socket';

/** 房主準備的輪播背景。只有舞台會讀，遙控器與其他頁面不載入。 */
class Store {
  settings = $state.raw<Backgrounds['settings']>({
    enabled: false,
    when: 'no_artwork',
    seconds: 20,
    shuffle: true,
  });
  items = $state.raw<Backgrounds['items']>([]);
  private turn = 0;
  private put(b: Backgrounds) {
    this.turn++;
    this.settings = b.settings;
    this.items = b.items;
  }
  /** 讀不到時沒有輪播，維持原本的背景；重新連線後再讀一次。 */
  private async load() {
    const turn = ++this.turn;
    try {
      const b = await api.backgrounds();
      if (turn === this.turn) this.put(b);
    } catch {
      /* 同上 */
    }
  }
  open(): () => void {
    const off = [
      socket.on('backgrounds_changed', (m) => this.put(m.backgrounds)),
      socket.on('welcome', () => void this.load()),
    ];
    void this.load();
    return () => {
      this.turn++;
      for (const f of off) f();
    };
  }
}
export const backgrounds = new Store();
