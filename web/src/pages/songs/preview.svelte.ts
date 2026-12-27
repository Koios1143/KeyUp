import { fileUrl, type Song } from '@/lib/api';
import { t } from '@/lib/i18n';
import { toast } from '@/lib/state/toast.svelte';
import { noListening, quiet } from '@/lib/state/where.svelte';
import type { FromShift, ToShift } from './shift.worklet';
import shiftUrl from './shift.worklet?worker&url';

/**
 * Each song has two paths: the original key passes straight through, other keys go through the
 * pitch shifter.
 */
type Playing = {
  id: string;
  el: HTMLAudioElement;
  source: AudioNode;
  dry: GainNode;
  wet: GainNode;
  gain: GainNode;
  key: number;
  shift: Shifter | null;
  late?: ReturnType<typeof setTimeout>;
};
type Shifter = { node: AudioWorkletNode; /** Milliseconds */ lag: number };
const KEY = 'kara_preview_volume',
  OPEN = 20000;
/**
 * On a song change the old one is withdrawn first and the new one follows immediately; starting
 * from silence it comes in slowly, so it does not startle. In milliseconds.
 */
export const TIMES = {
  out: 150,
  in: 220,
  first: 800,
  waiting: 120,
  leave: 260,
  start: 350,
  muffle: 650,
  key: 70,
} as const;
const saved = () => {
  try {
    const v = parseFloat(localStorage.getItem(KEY) ?? '');
    return v >= 0 && v <= 1 ? v : 0.55;
  } catch {
    return 0.55;
  }
};

/**
 * One audio path shared by all previews: each song fades in and out on its own, then all pass
 * through the filter and volume.
 */
class Bus {
  readonly ctx = new AudioContext({ latencyHint: 'playback' });
  private low = this.ctx.createBiquadFilter();
  private high = this.ctx.createBiquadFilter();
  private out = this.ctx.createGain();
  constructor(v: number) {
    this.low.type = 'lowpass';
    this.low.frequency.value = OPEN;
    this.high.type = 'highpass';
    this.high.frequency.value = 10;
    this.out.gain.value = v;
    this.low.connect(this.high).connect(this.out).connect(this.ctx.destination);
  }
  add(id: string, el: HTMLAudioElement): Playing {
    const [dry, wet, gain] = [1, 0, 0].map((v) => {
        const g = this.ctx.createGain();
        g.gain.value = v;
        return g;
      }),
      source = this.ctx.createMediaElementSource(el);
    source.connect(dry).connect(gain);
    wet.connect(gain);
    gain.connect(this.low);
    return { id, el, source, dry, wet, gain, key: 0, shift: null };
  }
  private spare: Shifter[] = [];
  private module?: Promise<void>;
  /**
   * A used pitch shifter is kept for the next song; at most two are needed at once (one in and one
   * out during a change).
   */
  private async shifter(): Promise<Shifter> {
    const old = this.spare.pop();
    if (old) {
      old.node.port.postMessage({ t: 'fresh' } satisfies ToShift);
      return old;
    }
    await (this.module ??= this.ctx.audioWorklet.addModule(shiftUrl));
    const node = new AudioWorkletNode(this.ctx, 'kara-shift', {
      numberOfInputs: 1,
      numberOfOutputs: 1,
      outputChannelCount: [2],
    });
    return new Promise((done, fail) => {
      const id = setTimeout(() => fail(new Error('shift worklet')), 5000);
      node.port.onmessage = (e: MessageEvent<FromShift>) => {
        clearTimeout(id);
        done({ node, lag: e.data.latency * 1000 });
      };
    });
  }
  /** Change key. `now`: nothing is audible yet, so switch directly without a handover. */
  async tune(p: Playing, key: number, now = false) {
    const was = p.key;
    p.key = key;
    if (p.shift && key) p.shift.node.port.postMessage({ t: 'key', key } satisfies ToShift);
    if (!key === !was) return;
    clearTimeout(p.late);
    if (!key) {
      this.swap(p, false, now);
      return;
    }
    if (!p.shift) {
      const s = await this.shifter().catch((e: unknown) => {
        console.warn('[preview] key change unavailable:', e);
        return null;
      });
      if (!s) return;
      if (!p.key || p.shift || !p.el.src) {
        this.spare.push(s);
        return;
      }
      p.shift = s;
      s.node.port.postMessage({ t: 'key', key: p.key } satisfies ToShift);
      p.source.connect(s.node).connect(p.wet);
    }
    // The shifted audio comes out a little later; switch once it has sound, so there is no gap.
    if (now) this.swap(p, true, true);
    else p.late = setTimeout(() => this.swap(p, true, false), p.shift!.lag + 30);
  }
  private swap(p: Playing, wet: boolean, now: boolean) {
    this.ramp(p.wet.gain, wet ? 1 : 0, now ? 1 : TIMES.key);
    this.ramp(p.dry.gain, wet ? 0 : 1, now ? 1 : TIMES.key);
  }
  remove(p: Playing) {
    clearTimeout(p.late);
    p.source.disconnect();
    p.gain.disconnect();
    p.wet.disconnect();
    if (p.shift) {
      p.shift.node.disconnect();
      this.spare.push(p.shift);
      p.shift = null;
    }
  }
  ramp(p: AudioParam, to: number, ms: number, curve: 'line' | 'log' = 'line') {
    const t = this.ctx.currentTime,
      v = p.value;
    p.cancelScheduledValues(t);
    p.setValueAtTime(v, t);
    if (curve === 'log') p.exponentialRampToValueAtTime(to, t + ms / 1000);
    else p.linearRampToValueAtTime(to, t + ms / 1000);
  }
  volume(v: number, ms = 60) {
    this.ramp(this.out.gain, v, ms);
  }
  /** Like listening through a door: both bass and treble are cut away. */
  muffle(on: boolean, ms: number) {
    this.ramp(this.low.frequency, on ? 900 : OPEN, ms, 'log');
    this.ramp(this.high.frequency, on ? 160 : 10, ms, 'log');
  }
}

/**
 * Previews from the chorus while choosing songs. When to change songs is decided by the song
 * selection page (only once settled); this only handles how the audio is joined.
 * Starting to sing does not cut to silence: `hold` muffles the music and keeps it under the
 * preparation screen, and it is removed only when singing actually starts.
 */
class Previewer {
  /** The audible song. */
  heard = $state<string | null>(null);
  /**
   * A song the user played explicitly: when someone is singing in the same place, automatic
   * previews stop, but this one continues.
   */
  asked = $state<string | null>(null);
  /** Stopped in place until the user presses play again. */
  paused = $state(false);
  volume = $state(saved());
  private want: Song | null = null;
  private cur: Playing | null = null;
  /**
   * The song still loading. There can be only one; on a song change the old one is canceled
   * immediately.
   */
  private coming: Playing | null = null;
  private wait?: ReturnType<typeof setTimeout>;
  private seen = -1;
  private seenAt = 0;
  private gate?: () => void;
  private bus?: Bus;
  private dull = false;
  private key = 0;
  /**
   * The song handed to the stage. It keeps playing even after leaving the song selection page
   * during this time.
   */
  private held: string | null = null;
  private tired?: ReturnType<typeof setTimeout>;
  /** The position just left on the stage; returning to the same song continues from here. */
  private from: {
    id: string;
    ms: number;
    /** Position chosen by the user */
    exact?: boolean;
  } | null = null;

  play(song: Song) {
    if (quiet.on) {
      this.cut();
      return;
    }
    if (this.asked !== song.id) this.asked = null;
    const was = !!this.held;
    if (was) this.let();
    this.muffle(false);
    if (this.want?.id === song.id) {
      if (was && this.cur) this.fade(this.cur, 1, TIMES.first);
      return;
    }
    this.want = song;
    clearTimeout(this.wait);
    this.gate?.();
    const c = this.cur;
    if (c?.id === song.id) {
      this.cancel();
      this.fade(c, 1, TIMES.in);
      return;
    }
    // The new song is usually ready right away; when there is a real wait, the old one recedes to
    // the background first.
    if (c) this.wait = setTimeout(() => this.fade(c, 0.35, TIMES.out), TIMES.waiting);
    this.load(song);
  }
  /**
   * The user pressed play or chose where to listen from. Without a position it resumes, starting
   * from the chorus the first time. Returns whether it started.
   */
  listen(song: Song, ms?: number) {
    const no = noListening();
    if (no) {
      toast(t(no === 'host' ? 'common.host_playing' : 'songs.listen.mic'));
      return false;
    }
    this.asked = song.id;
    const c = this.cur;
    if (c?.id === song.id) {
      this.cancel();
      this.want = song;
      if (ms !== undefined) c.el.currentTime = ms / 1000;
      this.paused = false;
      void this.bus?.ctx.resume();
      this.fade(c, 1, TIMES.in);
      void c.el.play().catch(() => {});
      return true;
    }
    this.from = ms === undefined ? null : { id: song.id, ms, exact: true };
    this.want = null;
    this.play(song);
    return true;
  }
  /** Stop in place. */
  pause() {
    const c = this.cur;
    if (!c) {
      this.stop();
      return;
    }
    this.asked = c.id;
    this.paused = true;
    c.el.pause();
  }
  /** Playback position (milliseconds), available while paused too. */
  position() {
    const c = this.cur;
    return c ? c.el.currentTime * 1000 : null;
  }
  /**
   * What is heard is the key to be sung. During a song change the old song stays as it is, and the
   * new one has the new key as soon as it sounds.
   */
  tune(key: number) {
    this.key = key;
    const c = this.cur;
    if (c && c.id === (this.held ?? this.want?.id) && c.key !== key) void this.bus?.tune(c, key);
  }
  stop() {
    if (this.held) return;
    this.asked = null;
    this.want = null;
    clearTimeout(this.wait);
    this.gate?.();
    this.cancel();
    this.leave(TIMES.leave);
  }
  /** The host started playing a song: go quiet, whatever is happening. */
  private cut = () => {
    this.let();
    this.asked = null;
    this.want = null;
    clearTimeout(this.wait);
    this.gate?.();
    this.cancel();
    this.leave(TIMES.out);
  };
  private cancel() {
    const c = this.coming;
    this.coming = null;
    if (c) this.drop(c);
  }
  /** Muffle when the song cannot be found or the preparation screen is entered. */
  muffle(on: boolean, ms: number = TIMES.muffle) {
    if (on === this.dull || !this.bus) return;
    this.dull = on;
    this.bus.muffle(on, ms);
  }
  /**
   * Entering the preparation screen: muffle, lower and keep playing. If preparation does not
   * finish, wait at most 20 seconds.
   */
  hold(id: string) {
    const c = this.cur;
    if (!c || c.id !== id) return;
    this.held = id;
    this.muffle(true);
    this.fade(c, 0.6, TIMES.muffle);
    clearTimeout(this.tired);
    this.tired = setTimeout(() => this.release(), 20_000);
  }
  /**
   * The stage reports the current song and phase: continue while it is still preparing the same
   * song, otherwise drop it.
   */
  staged(phase: string, id: string | undefined, key?: number) {
    if (this.held && !(phase === 'ready' && id === this.held) && phase !== 'idle') this.release();
    else if (this.held && id === this.held && key !== undefined) this.tune(key);
  }
  release(ms: number = TIMES.start) {
    if (!this.held) return;
    this.let();
    this.want = null;
    this.cancel();
    this.leave(ms);
  }
  /**
   * When returning from the stage to song selection, continue listening from where singing stopped.
   */
  resume(id: string, ms: number) {
    this.from = { id, ms };
  }
  private let() {
    this.held = null;
    clearTimeout(this.tired);
  }
  /** Pause when the page is hidden, and resume on return. */
  hush(on: boolean) {
    const c = this.cur;
    if (c) {
      if (on) c.el.pause();
      else if (!this.paused) void c.el.play().catch(() => {});
    }
  }
  setVolume(v: number) {
    this.volume = v;
    try {
      localStorage.setItem(KEY, String(v));
    } catch {
      /* Ignore */
    }
    this.bus?.volume(v);
  }
  /**
   * The position being heard now (milliseconds). When the player updates more slowly than the
   * screen, fill in the time between.
   */
  time(): number | null {
    const el = this.cur?.el;
    if (!el || el.paused || el.seeking || el.readyState < 3) return null;
    const t = el.currentTime * 1000,
      now = performance.now();
    if (t !== this.seen) {
      this.seen = t;
      this.seenAt = now;
    }
    return (
      t +
      Math.min(80, now - this.seenAt) -
      (this.cur?.key && this.cur.shift ? this.cur.shift.lag : 0)
    );
  }
  private load(song: Song) {
    this.cancel();
    const a = song.stems.original ?? song.stems.instrumental;
    if (!a || !song.readiness.playable) {
      clearTimeout(this.wait);
      this.leave(TIMES.leave);
      return;
    }
    const back =
      this.from?.id === song.id && (this.from.exact || this.from.ms < song.duration_ms - 8000)
        ? this.from.ms
        : null;
    this.from = null;
    const bus = (this.bus ??= new Bus(this.volume)),
      el = new Audio(),
      start = song.preview_ms / 1000,
      from = back === null ? start : back / 1000;
    el.preload = 'auto';
    el.src = `${fileUrl(song.id, a.path)}#t=${from}`;
    const me = (this.coming = bus.add(song.id, el));
    quiet.take(this.cut);
    el.addEventListener(
      'loadedmetadata',
      () => {
        if (Math.abs(el.currentTime - from) > 1) el.currentTime = from;
      },
      { once: true },
    );
    // Return to the chorus after it ends.
    el.addEventListener('ended', () => {
      if (this.cur !== me || quiet.on) return;
      bus.ramp(me.gain.gain, 0, 1);
      el.currentTime = start;
      el.play().then(
        () => this.fade(me, 1, TIMES.first),
        () => {},
      );
    });
    const ask = () => {
      const go = () => {
        this.gate?.();
        void bus.ctx.resume();
        if (this.want?.id === song.id && this.cur !== me) this.load(song);
      };
      this.gate = () => {
        removeEventListener('pointerup', go);
        removeEventListener('keyup', go);
        this.gate = undefined;
      };
      addEventListener('pointerup', go);
      addEventListener('keyup', go);
    };
    void bus.ctx.resume();
    el.play().then(
      () => {
        if (this.coming !== me) return;
        this.coming = null;
        clearTimeout(this.wait);
        const fresh = !this.cur;
        this.leave(TIMES.out);
        this.cur = me;
        this.paused = false;
        this.heard = song.id;
        if (this.key) void bus.tune(me, this.key, true);
        if (document.hidden) el.pause();
        this.fade(me, 1, fresh ? TIMES.first : TIMES.in);
        if (bus.ctx.state !== 'running') ask();
      },
      (e: Error) => {
        if (this.coming !== me) return;
        this.cancel();
        clearTimeout(this.wait);
        this.leave(TIMES.leave);
        // Browsers allow playback only after the user's first interaction.
        if (e.name === 'NotAllowedError') ask();
      },
    );
  }
  private drop(c: Playing) {
    c.el.pause();
    c.el.removeAttribute('src');
    c.el.load();
    this.bus?.remove(c);
  }
  private leave(ms: number) {
    const c = this.cur;
    this.cur = null;
    this.heard = null;
    this.paused = false;
    if (!c) return;
    this.fade(c, 0, ms);
    setTimeout(() => {
      this.drop(c);
      if (!this.cur) this.muffle(false, 1);
    }, ms + 40);
  }
  private fade(c: Playing, to: number, ms: number) {
    this.bus?.ramp(c.gain.gain, to, ms);
  }
}
export const previewer = new Previewer();
