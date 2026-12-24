import { fileUrl, type Song } from '@/lib/api';

type Playing = { id: string; el: HTMLAudioElement; fade: number };
const KEY = 'kara_preview_volume', SETTLE = 280, DUCK = 0.35;
const saved = () => { try { const v = parseFloat(localStorage.getItem(KEY) ?? ''); return v >= 0 && v <= 1 ? v : 0.55; } catch { return 0.55; } };

/** 停在一首歌後從副歌試聽。新的歌準備好才交叉淡化，捲動時不會斷斷續續。 */
class Previewer {
  /** 聽得到的歌。 */ heard = $state<string | null>(null);
  volume = $state(saved());
  private want: Song | null = null; private cur: Playing | null = null; private wait?: ReturnType<typeof setTimeout>; private seen = -1; private seenAt = 0; private gate?: () => void;

  play(song: Song) {
    if (this.want?.id === song.id) return; this.want = song; clearTimeout(this.wait); this.gate?.(); const c = this.cur;
    if (c?.id === song.id) { this.fade(c, 1, 250); return; } if (c) this.fade(c, DUCK, 200);
    this.wait = setTimeout(() => this.load(song), SETTLE);
  }
  stop() { this.want = null; clearTimeout(this.wait); this.gate?.(); this.leave(260); }
  /** 頁面隱藏時暫停，回來時繼續。 */
  hush(on: boolean) { const c = this.cur; if (c) { if (on) c.el.pause(); else void c.el.play().catch(() => {}); } }
  setVolume(v: number) { this.volume = v; try { localStorage.setItem(KEY, String(v)); } catch { /* 略 */ } const c = this.cur; if (c) { cancelAnimationFrame(c.fade); c.el.volume = v; } }
  /** 現在聽到的位置（毫秒）。播放器更新得比畫面慢時補上中間的時間。 */
  time(): number | null {
    const el = this.cur?.el; if (!el || el.paused || el.seeking || el.readyState < 3) return null; const t = el.currentTime * 1000, now = performance.now(); if (t !== this.seen) { this.seen = t; this.seenAt = now; } return t + Math.min(80, now - this.seenAt);
  }
  private load(song: Song) {
    const a = song.stems.original ?? song.stems.instrumental; if (!a || !song.readiness.playable) { this.leave(260); return; }
    const el = new Audio(), from = song.preview_ms / 1000, me: Playing = { id: song.id, el, fade: 0 }; el.preload = 'auto'; el.volume = 0; el.src = `${fileUrl(song.id, a.path)}#t=${from}`;
    el.addEventListener('loadedmetadata', () => { if (Math.abs(el.currentTime - from) > 1) el.currentTime = from; }, { once: true });
    // 播完後回到副歌。
    el.addEventListener('ended', () => { if (this.cur !== me) return; cancelAnimationFrame(me.fade); el.volume = 0; el.currentTime = from; el.play().then(() => this.fade(me, 1, 500), () => {}); });
    el.play().then(() => { if (this.want?.id !== song.id) { this.drop(el); return; } this.leave(450); this.cur = me; this.heard = song.id; if (document.hidden) el.pause(); this.fade(me, 1, 550); }, (e: Error) => {
      this.drop(el); if (this.want?.id !== song.id) return; this.leave(260);
      // 瀏覽器要等使用者第一次操作才允許播放。
      if (e.name === 'NotAllowedError') { const go = () => { this.gate?.(); if (this.want?.id === song.id) this.load(song); }; this.gate = () => { removeEventListener('pointerup', go); removeEventListener('keyup', go); this.gate = undefined; }; addEventListener('pointerup', go); addEventListener('keyup', go); }
    });
  }
  private drop(el: HTMLAudioElement) { el.pause(); el.removeAttribute('src'); }
  private leave(ms: number) { const c = this.cur; this.cur = null; this.heard = null; if (c) this.fade(c, 0, ms, () => this.drop(c.el)); }
  /** `to` 是相對於試聽音量的比例。兩首歌重疊時用等功率曲線，總音量不會掉下去。 */
  private fade(c: Playing, to: number, ms: number, done?: () => void) {
    cancelAnimationFrame(c.fade); const a = c.el.volume, b = to * this.volume, t0 = performance.now(); if (document.hidden) { c.el.volume = b; done?.(); return; }
    const f = () => { const k = Math.min(1, (performance.now() - t0) / ms), w = b > a ? Math.sin((k * Math.PI) / 2) : 1 - Math.cos((k * Math.PI) / 2); c.el.volume = Math.max(0, Math.min(1, a + (b - a) * w)); if (k < 1) c.fade = requestAnimationFrame(f); else done?.(); }; f();
  }
}
export const previewer = new Previewer();
