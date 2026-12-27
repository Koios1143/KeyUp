import { fileUrl, type Song } from '@/lib/api';
import { t } from '@/lib/i18n';
import { toast } from '@/lib/state/toast.svelte';
import { noListening, quiet } from '@/lib/state/where.svelte';
import type { FromShift, ToShift } from './shift.worklet';
import shiftUrl from './shift.worklet?worker&url';

/** 每首歌有兩條路：原 Key 直接通過，其他 Key 經過變調。 */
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
type Shifter = { node: AudioWorkletNode; /** 毫秒 */ lag: number };
const KEY = 'kara_preview_volume',
  OPEN = 20000;
/** 換歌時舊的先收、新的馬上接上；從安靜開始時慢慢進來，不會嚇到人。單位是毫秒。 */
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

/** 所有試聽共用的一條聲音路徑：每首歌各自淡入淡出，之後一起經過濾波與音量。 */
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
  /** 變調器用完留著給下一首；同時最多只需要兩個（換歌時一進一出）。 */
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
  /** 換 Key。`now`：還沒出聲，直接換過去，不必交接。 */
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
    // 變調的聲音晚一點才出來；等它有聲音再換過去，中間不會斷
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
  /** 像隔著一道門聽：低音與高音都收掉。 */
  muffle(on: boolean, ms: number) {
    this.ramp(this.low.frequency, on ? 900 : OPEN, ms, 'log');
    this.ramp(this.high.frequency, on ? 160 : 10, ms, 'log');
  }
}

/**
 * 選歌時從副歌試聽。換歌的時機由選歌頁決定（停穩才換），這裡只管聲音怎麼接。
 * 開始演唱時不會突然安靜：`hold` 讓音樂變悶、墊在準備畫面下面，真正開唱才收掉。
 */
class Previewer {
  /** 聽得到的歌。 */ heard = $state<string | null>(null);
  /** 使用者自己按播放的歌：同一個地方有人在唱時，自動的試聽會停，這首繼續。 */ asked = $state<
    string | null
  >(null);
  /** 停在原處，等使用者再按播放。 */ paused = $state(false);
  volume = $state(saved());
  private want: Song | null = null;
  private cur: Playing | null = null;
  /** 還在載入的那一首。只能有一首，換歌時舊的立刻取消。 */ private coming: Playing | null = null;
  private wait?: ReturnType<typeof setTimeout>;
  private seen = -1;
  private seenAt = 0;
  private gate?: () => void;
  private bus?: Bus;
  private dull = false;
  private key = 0;
  /** 交給舞台的歌。這段時間離開選歌頁也繼續播放。 */ private held: string | null = null;
  private tired?: ReturnType<typeof setTimeout>;
  /** 剛從舞台離開的位置，回到同一首時從這裡接著聽。 */ private from: {
    id: string;
    ms: number;
    /** 使用者選的位置 */ exact?: boolean;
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
    // 新的歌通常馬上就好；真的要等時，舊的先退到後面。
    if (c) this.wait = setTimeout(() => this.fade(c, 0.35, TIMES.out), TIMES.waiting);
    this.load(song);
  }
  /** 使用者按了播放，或選了要從哪裡聽。沒有指定位置時接著聽，第一次從副歌開始。回傳有沒有開始。 */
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
  /** 停在原處。 */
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
  /** 播到哪裡（毫秒），暫停時也有。 */
  position() {
    const c = this.cur;
    return c ? c.el.currentTime * 1000 : null;
  }
  /** 聽到的就是要唱的 Key。正在換歌時，舊的那首維持原樣，新的一出聲就是新的 Key。 */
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
  /** 主機開始播歌：不管在做什麼都安靜下來。 */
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
  /** 找不到歌或進入準備畫面時變悶。 */
  muffle(on: boolean, ms: number = TIMES.muffle) {
    if (on === this.dull || !this.bus) return;
    this.dull = on;
    this.bus.muffle(on, ms);
  }
  /** 進入準備畫面：變悶並放低，繼續播放。沒有準備好的話最多等 20 秒。 */
  hold(id: string) {
    const c = this.cur;
    if (!c || c.id !== id) return;
    this.held = id;
    this.muffle(true);
    this.fade(c, 0.6, TIMES.muffle);
    clearTimeout(this.tired);
    this.tired = setTimeout(() => this.release(), 20_000);
  }
  /** 舞台告訴我們目前的歌與階段：還在準備同一首就繼續，否則收掉。 */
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
  /** 離開舞台回來選歌時，從剛才唱到的地方接著聽。 */
  resume(id: string, ms: number) {
    this.from = { id, ms };
  }
  private let() {
    this.held = null;
    clearTimeout(this.tired);
  }
  /** 頁面隱藏時暫停，回來時繼續。 */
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
      /* 略 */
    }
    this.bus?.volume(v);
  }
  /** 現在聽到的位置（毫秒）。播放器更新得比畫面慢時補上中間的時間。 */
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
    // 播完後回到副歌。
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
        // 瀏覽器要等使用者第一次操作才允許播放。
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
