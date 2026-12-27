import { quiet } from '@/lib/state/where.svelte';
import { fileUrl, type Song } from '@/lib/api';

export const SOURCES = ['original', 'lead', 'instrumental', 'backing'] as const;
export type Source = (typeof SOURCES)[number];
export const RATES = [0.25, 0.5, 0.6, 0.75, 0.85, 1, 1.25];
type Segment = { a: number; b: number; loop: boolean };

/**
 * The editor's own player: plays one track at a time and keeps the position when switching tracks.
 * Pitch is preserved when slowed down.
 */
export class Player {
  playing = $state(false);
  waiting = $state(false);
  failed = $state(false);
  source = $state<Source>('original');
  rate = $state(1);
  /** For text display, updated about 10 times per second; use `now()` for animation. */
  at = $state(0);
  sources = $state.raw<Source[]>([]);
  segment = $state.raw<Segment | null>(null);
  duration = 0;
  /** Called once per frame (only during playback). */
  onframe: () => void = () => {};
  private els = new Map<Source, HTMLAudioElement>();
  private urls = new Map<Source, string>();
  private el: HTMLAudioElement | null = null;
  private raf = 0;
  private pos = 0;
  private last = 0;
  private seen = 0;
  private seenAt = 0;

  setSong(song: Song) {
    this.duration = song.duration_ms;
    this.urls.clear();
    for (const s of SOURCES) {
      const a = song.stems[s] ?? (s === 'lead' ? song.stems.vocals : undefined);
      if (a) this.urls.set(s, fileUrl(song.id, a.path));
    }
    this.sources = SOURCES.filter((s) => this.urls.has(s));
    if (!this.sources.includes(this.source)) this.source = this.sources[0] ?? 'original';
  }
  private element(s: Source): HTMLAudioElement | null {
    const old = this.els.get(s),
      url = this.urls.get(s);
    if (old || !url) return old ?? null;
    const el = new Audio();
    el.preload = 'auto';
    el.preservesPitch = true;
    el.src = url;
    this.els.set(s, el);
    el.addEventListener('error', () => {
      if (el === this.el) {
        this.failed = true;
        this.halt();
      }
    });
    el.addEventListener('waiting', () => {
      if (el === this.el) this.waiting = true;
    });
    el.addEventListener('playing', () => {
      if (el === this.el) this.waiting = false;
    });
    el.addEventListener('ended', () => {
      if (el === this.el) this.halt();
    });
    return el;
  }
  /**
   * Current position (milliseconds). When the time reported by the browser updates slowly, fill in
   * with the elapsed time.
   */
  now(): number {
    const el = this.el;
    if (!el || !this.playing) return this.pos;
    const t = el.currentTime * 1000,
      n = performance.now();
    if (t !== this.seen) {
      this.seen = t;
      this.seenAt = n;
    }
    return Math.min(
      this.duration || Infinity,
      t + (this.waiting || el.paused ? 0 : Math.min(120, n - this.seenAt) * this.rate),
    );
  }
  async play(seg: Segment | null = null) {
    const el = this.element(this.source);
    if (!el) {
      this.failed = true;
      return;
    }
    if (!quiet.ask(this.hush)) {
      this.halt();
      return;
    }
    if (this.el && this.el !== el) this.el.pause();
    this.el = el;
    this.failed = false;
    this.segment = seg;
    let from = seg
      ? seg.loop && this.pos > seg.a && this.pos < seg.b - 60
        ? this.pos
        : seg.a
      : this.pos;
    if (from >= this.duration - 50) from = 0;
    el.playbackRate = this.rate;
    this.put(el, from);
    this.playing = true;
    try {
      await el.play();
    } catch (e) {
      if ((e as Error).name === 'AbortError') return;
      this.failed = true;
      this.halt();
      return;
    }
    if (this.playing && this.el === el) {
      cancelAnimationFrame(this.raf);
      this.raf = requestAnimationFrame(this.frame);
    } else el.pause();
  }
  private put(el: HTMLAudioElement, ms: number) {
    this.pos = ms;
    this.at = ms;
    this.seen = -1;
    el.currentTime = ms / 1000;
  }
  private frame = (n: number) => {
    if (!this.playing || !this.el) return;
    const t = this.now(),
      s = this.segment;
    this.pos = t;
    if (n - this.last > 90) {
      this.last = n;
      this.at = t;
    }
    if (s && t >= s.b) {
      if (s.loop) this.put(this.el, s.a);
      else {
        this.halt();
        this.pos = this.at = s.a;
        this.onframe();
        return;
      }
    }
    this.onframe();
    this.raf = requestAnimationFrame(this.frame);
  };
  private hush = () => this.pause();
  private halt() {
    quiet.done(this.hush);
    cancelAnimationFrame(this.raf);
    this.playing = false;
    this.waiting = false;
    this.segment = null;
    this.at = this.pos;
    this.el?.pause();
    this.onframe();
  }
  pause() {
    if (!this.playing) return;
    this.pos = this.now();
    this.halt();
  }
  toggle(seg: Segment | null = null) {
    if (this.playing) this.pause();
    else void this.play(seg);
  }
  /** The user jumped somewhere: leave the segment being played. */
  seek(ms: number) {
    const t = Math.min(this.duration, Math.max(0, ms));
    if (this.segment && (t < this.segment.a || t > this.segment.b)) this.segment = null;
    if (this.el && this.playing) this.put(this.el, t);
    else {
      this.pos = t;
      this.at = t;
    }
    this.onframe();
  }
  setRate(r: number) {
    this.rate = r;
    if (this.el) this.el.playbackRate = r;
  }
  setSource(s: Source) {
    if (s === this.source) return;
    const was = this.playing,
      seg = this.segment;
    if (was) {
      this.pos = this.now();
      this.el?.pause();
    }
    this.source = s;
    this.failed = false;
    if (was) {
      const at = this.pos;
      void this.play(seg ? { ...seg } : null).then(() => {
        if (this.el && seg) this.put(this.el, at);
      });
    }
  }
  dispose() {
    this.halt();
    this.onframe = () => {};
    for (const el of this.els.values()) {
      el.pause();
      el.removeAttribute('src');
      el.load();
    }
    this.els.clear();
    this.el = null;
  }
}
