import { api, type Backgrounds } from '@/lib/api';
import { socket } from '@/lib/state/socket';

/**
 * Slideshow backgrounds prepared by the owner. Only the stage reads them; the remote and other
 * pages do not load them.
 */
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
  /**
   * Without them there is no slideshow and the existing background stays; read again after
   * reconnecting.
   */
  private async load() {
    const turn = ++this.turn;
    try {
      const b = await api.backgrounds();
      if (turn === this.turn) this.put(b);
    } catch {
      /* Same as above */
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
