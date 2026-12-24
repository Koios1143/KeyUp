import { fileUrl, type Song } from '@/lib/api';

type Playing = { id: string; el: HTMLAudioElement; gain: GainNode };
const KEY = 'kara_preview_volume', OPEN = 20000;
/** 換歌時舊的先收、新的馬上接上；從安靜開始時慢慢進來，不會嚇到人。單位是毫秒。 */
export const TIMES = { out: 150, in: 220, first: 800, waiting: 120, leave: 260, start: 350, muffle: 650 } as const;
const saved = () => { try { const v = parseFloat(localStorage.getItem(KEY) ?? ''); return v >= 0 && v <= 1 ? v : 0.55; } catch { return 0.55; } };

/** 所有試聽共用的一條聲音路徑：每首歌各自淡入淡出，之後一起經過濾波與音量。 */
class Bus {
  readonly ctx = new AudioContext({ latencyHint: 'playback' }); private low = this.ctx.createBiquadFilter(); private high = this.ctx.createBiquadFilter(); private out = this.ctx.createGain();
  constructor(v: number) { this.low.type = 'lowpass'; this.low.frequency.value = OPEN; this.high.type = 'highpass'; this.high.frequency.value = 10; this.out.gain.value = v; this.low.connect(this.high).connect(this.out).connect(this.ctx.destination); }
  add(el: HTMLAudioElement) { const g = this.ctx.createGain(); g.gain.value = 0; this.ctx.createMediaElementSource(el).connect(g).connect(this.low); return g; }
  ramp(p: AudioParam, to: number, ms: number, curve: 'line' | 'log' = 'line') { const t = this.ctx.currentTime, v = p.value; p.cancelScheduledValues(t); p.setValueAtTime(v, t); if (curve === 'log') p.exponentialRampToValueAtTime(to, t + ms / 1000); else p.linearRampToValueAtTime(to, t + ms / 1000); }
  volume(v: number, ms = 60) { this.ramp(this.out.gain, v, ms); }
  /** 像隔著一道門聽：低音與高音都收掉。 */
  muffle(on: boolean, ms: number) { this.ramp(this.low.frequency, on ? 900 : OPEN, ms, 'log'); this.ramp(this.high.frequency, on ? 160 : 10, ms, 'log'); }
}

/**
 * 選歌時從副歌試聽。換歌的時機由選歌頁決定（停穩才換），這裡只管聲音怎麼接。
 * 開始演唱時不會突然安靜：`hold` 讓音樂變悶、墊在準備畫面下面，真正開唱才收掉。
 */
class Previewer {
  /** 聽得到的歌。 */ heard = $state<string | null>(null);
  volume = $state(saved());
  private want: Song | null = null; private cur: Playing | null = null; private wait?: ReturnType<typeof setTimeout>; private seen = -1; private seenAt = 0; private gate?: () => void; private bus?: Bus; private dull = false;
  /** 交給舞台的歌。這段時間離開選歌頁也繼續播放。 */ private held: string | null = null; private tired?: ReturnType<typeof setTimeout>;
  /** 剛從舞台離開的位置，回到同一首時從這裡接著聽。 */ private from: { id: string; ms: number } | null = null;

  play(song: Song) {
    const was = !!this.held; if (was) this.let(); this.muffle(false); if (this.want?.id === song.id) { if (was && this.cur) this.fade(this.cur, 1, TIMES.first); return; } this.want = song; clearTimeout(this.wait); this.gate?.(); const c = this.cur;
    if (c?.id === song.id) { this.fade(c, 1, TIMES.in); return; }
    // 新的歌通常馬上就好；真的要等時，舊的先退到後面。
    if (c) this.wait = setTimeout(() => this.fade(c, 0.35, TIMES.out), TIMES.waiting); this.load(song);
  }
  stop() { if (this.held) return; this.want = null; clearTimeout(this.wait); this.gate?.(); this.leave(TIMES.leave); }
  /** 找不到歌或進入準備畫面時變悶。 */
  muffle(on: boolean, ms: number = TIMES.muffle) { if (on === this.dull || !this.bus) return; this.dull = on; this.bus.muffle(on, ms); }
  /** 進入準備畫面：變悶並放低，繼續播放。沒有準備好的話最多等 20 秒。 */
  hold(id: string) { const c = this.cur; if (!c || c.id !== id) return; this.held = id; this.muffle(true); this.fade(c, 0.6, TIMES.muffle); clearTimeout(this.tired); this.tired = setTimeout(() => this.release(), 20_000); }
  /** 舞台告訴我們目前的歌與階段：還在準備同一首就繼續，否則收掉。 */
  staged(phase: string, id: string | undefined) { if (this.held && !(phase === 'ready' && id === this.held) && phase !== 'idle') this.release(); }
  release(ms: number = TIMES.start) { if (!this.held) return; this.let(); this.want = null; this.leave(ms); }
  /** 離開舞台回來選歌時，從剛才唱到的地方接著聽。 */
  resume(id: string, ms: number) { this.from = { id, ms }; }
  private let() { this.held = null; clearTimeout(this.tired); }
  /** 頁面隱藏時暫停，回來時繼續。 */
  hush(on: boolean) { const c = this.cur; if (c) { if (on) c.el.pause(); else void c.el.play().catch(() => {}); } }
  setVolume(v: number) { this.volume = v; try { localStorage.setItem(KEY, String(v)); } catch { /* 略 */ } this.bus?.volume(v); }
  /** 現在聽到的位置（毫秒）。播放器更新得比畫面慢時補上中間的時間。 */
  time(): number | null {
    const el = this.cur?.el; if (!el || el.paused || el.seeking || el.readyState < 3) return null; const t = el.currentTime * 1000, now = performance.now(); if (t !== this.seen) { this.seen = t; this.seenAt = now; } return t + Math.min(80, now - this.seenAt);
  }
  private load(song: Song) {
    const a = song.stems.original ?? song.stems.instrumental; if (!a || !song.readiness.playable) { clearTimeout(this.wait); this.leave(TIMES.leave); return; }
    const back = this.from?.id === song.id && this.from.ms < song.duration_ms - 8000 ? this.from.ms : null; this.from = null;
    const bus = (this.bus ??= new Bus(this.volume)), el = new Audio(), start = song.preview_ms / 1000, from = back === null ? start : back / 1000; el.preload = 'auto'; el.src = `${fileUrl(song.id, a.path)}#t=${from}`; const me: Playing = { id: song.id, el, gain: bus.add(el) };
    el.addEventListener('loadedmetadata', () => { if (Math.abs(el.currentTime - from) > 1) el.currentTime = from; }, { once: true });
    // 播完後回到副歌。
    el.addEventListener('ended', () => { if (this.cur !== me) return; bus.ramp(me.gain.gain, 0, 1); el.currentTime = start; el.play().then(() => this.fade(me, 1, TIMES.first), () => {}); });
    const ask = () => { const go = () => { this.gate?.(); void bus.ctx.resume(); if (this.want?.id === song.id && this.cur !== me) this.load(song); }; this.gate = () => { removeEventListener('pointerup', go); removeEventListener('keyup', go); this.gate = undefined; }; addEventListener('pointerup', go); addEventListener('keyup', go); };
    void bus.ctx.resume();
    el.play().then(() => {
      if (this.want?.id !== song.id) { this.drop(me); return; } clearTimeout(this.wait); const fresh = !this.cur; this.leave(TIMES.out); this.cur = me; this.heard = song.id; if (document.hidden) el.pause(); this.fade(me, 1, fresh ? TIMES.first : TIMES.in);
      if (bus.ctx.state !== 'running') ask();
    }, (e: Error) => {
      this.drop(me); if (this.want?.id !== song.id) return; clearTimeout(this.wait); this.leave(TIMES.leave);
      // 瀏覽器要等使用者第一次操作才允許播放。
      if (e.name === 'NotAllowedError') ask();
    });
  }
  private drop(c: Playing) { c.el.pause(); c.el.removeAttribute('src'); c.gain.disconnect(); }
  private leave(ms: number) { const c = this.cur; this.cur = null; this.heard = null; if (!c) return; this.fade(c, 0, ms); setTimeout(() => { this.drop(c); if (!this.cur) this.muffle(false, 1); }, ms + 40); }
  private fade(c: Playing, to: number, ms: number) { this.bus?.ramp(c.gain.gain, to, ms); }
}
export const previewer = new Previewer();
