import {
  fileUrl,
  type Asset,
  type Chart,
  type GuideVoice,
  type LiveScore,
  type Mix,
  type Part,
  type PitchFrame,
  type ScoreResult,
  type Song,
  type VoiceFx,
} from '@/lib/api';
import AnalysisWorker from './analysis.worker?worker';
import type { FromWorker, ToWorker, Voice } from './analysis.worker';
import { chirp, type Calibration } from './calibrate';
import { followClock, HeardClock, Timeline } from './clock';
import { decodeStem } from './decode';
import { DEFAULT_MICS, Mics, type MicOptions } from './mics';
import type { FromPlayer, ToPlayer } from './player.worklet';
import playerUrl from './player.worklet?worker&url';
import type { Recorded, Voiced } from './take';
import { SR } from './timeline';
import {
  Emitter,
  type EngineEvents,
  type EngineState,
  type LoadOptions,
  type Singer,
  type SongSource,
  type StageEngine,
  type Tune,
} from './types';
import { BASIC_FX, loadVoice, WEB_FX } from './voice';

const DEFAULT_TUNE: Tune = {
  playing: false,
  rate: 1,
  key: 0,
  mix: { instrumental: 0.9, lead: 0, backing: 0.5, mic: 1 },
  loop: null,
  fillIn: false,
  voice: null,
};
/** 與原生引擎相同的選擇順序：伴奏＋主唱＋和聲，其次伴奏＋人聲，最後原曲。 */
export function pickStems(song: Song): [Asset | null, Asset | null, Asset | null] | null {
  const s = song.stems;
  if (s.instrumental)
    return s.lead
      ? [s.instrumental, s.lead, s.backing ?? null]
      : s.vocals
        ? [s.instrumental, s.vocals, null]
        : [s.instrumental, null, s.backing ?? null];
  return s.original ? [s.original, null, null] : null;
}

/** 導唱只播其中一人時，代替主唱的那一軌。只有男女分得開的歌才有。 */
export const soloStem = (song: Song, voice: GuideVoice | null | undefined): Asset | null => {
  const s = song.stems;
  return (voice && s.instrumental && s.male && s.female && s[voice]) || null;
};
const linear = (a: Asset | null) =>
  a ? 10 ** (Math.max(-40, Math.min(24, a.gain_db || 0)) / 20) : 0;

/** 評分模組多久沒有回答就放棄成績。下一首歌不能因此卡住。 */
const FINISH_MS = 5000;
/** 這個人在這首歌裡固定的代號，換麥克風時不變。 */
export const singerKey = (s: Singer) => [s.part, s.profile?.id ?? '', s.memberId ?? ''].join('|');

/** 瀏覽器播放引擎。聲音、麥克風與評分都在這台裝置上完成。 */
export class BrowserEngine implements StageEngine {
  readonly kind = 'browser' as const;
  get fx() {
    return this.mics.full || !this.mics.states.some((s) => s.status === 'on') ? WEB_FX : BASIC_FX;
  }
  state: EngineState = {
    status: 'empty',
    loaded: 0,
    buffering: false,
    locked: true,
    scoring: false,
    mics: [],
  };
  readonly ctx: AudioContext;
  readonly mics: Mics;
  readonly ready: Promise<void>;
  private events = new Emitter();
  private player: AudioWorkletNode | null = null;
  private worker = new AnalysisWorker();
  private master: GainNode;
  private chorus: GainNode;
  private time = new Timeline(3);
  private heard = new HeardClock();
  private tune: Tune = structuredClone(DEFAULT_TUNE);
  private gains: [number, number, number] = [1, 1, 1];
  private guide: number | null = null;
  private streams = 0;
  /** 主唱那一軌現在是哪個檔案；`busy` 是第一次還沒讀完，`off` 是換檔案時先靜音。 */
  private lead: { path: string | null; busy: boolean; off: boolean; swap: AbortController | null } =
    { path: null, busy: false, off: false, swap: null };
  private abort: AbortController | null = null;
  private singers: Singer[] = [];
  private source: {
    src: SongSource;
    opts: LoadOptions;
    /** 音訊引擎就緒前先記著，就緒後一次送出 */ up: boolean;
  } | null = null;
  private jobs = new Map<number, (v: unknown) => void>();
  private serial = 0;
  private micOpts: MicOptions = { ...DEFAULT_MICS, mics: [] };
  private timers = new Set<ReturnType<typeof setTimeout>>();
  private shifted = 0;
  private chartNow: Chart | null = null;
  private delay = 0;
  private clock: (() => number) | null = null;
  private slew = 1;
  private follower?: ReturnType<typeof setInterval>;
  private dead = false;
  private deaf = false;
  broken = false;

  constructor() {
    // 固定 48 kHz：與歌曲包相同，分段解碼才不會在接縫重新取樣
    this.ctx = new AudioContext({ sampleRate: SR, latencyHint: 'interactive' });
    this.master = this.ctx.createGain();
    this.master.connect(this.ctx.destination);
    this.chorus = this.ctx.createGain();
    this.chorus.connect(this.ctx.destination);
    this.mics = new Mics(
      this.ctx,
      (index, port) => this.work({ t: 'mic', index, port }, [port]),
      (index) => this.work({ t: 'unmic', index }),
      () => {
        this.patch({ mics: this.mics.states });
        this.options();
      },
      loadVoice(this.ctx),
    );
    this.worker.onmessage = (e: MessageEvent<FromWorker>) => this.fromWorker(e.data);
    this.worker.onerror = (e) => {
      console.error('[stage] analysis worker', e.message ?? e);
      if (this.state.scoring) return;
      this.deaf = true;
      for (const done of [...this.jobs.values()]) done(null);
    };
    this.ctx.onstatechange = () => {
      this.heard.reset();
      this.patch({ locked: this.ctx.state !== 'running' });
    };
    this.ready = this.start();
    this.ready.catch((e) => {
      console.error('[stage] engine', e);
      this.broken = true;
      this.patch({ status: 'failed' });
    });
  }
  private async start() {
    await this.ctx.audioWorklet.addModule(playerUrl);
    if (this.dead) return;
    const p = (this.player = new AudioWorkletNode(this.ctx, 'kara-player', {
      numberOfInputs: 0,
      numberOfOutputs: 1,
      outputChannelCount: [2],
    }));
    p.connect(this.master);
    p.port.onmessage = (e: MessageEvent<FromPlayer>) => this.fromPlayer(e.data);
    p.onprocessorerror = () => {
      console.error('[stage] audio processor stopped');
      this.broken = true;
      this.patch({ status: 'failed' });
    };
    const ch = new MessageChannel();
    this.play({ t: 'link', port: ch.port1 }, [ch.port1]);
    this.work({ t: 'init', sr: SR, player: ch.port2 }, [ch.port2]);
    this.options();
    void this.ctx.resume().catch(() => {});
  }
  private play(m: ToPlayer, transfer: Transferable[] = []) {
    this.player?.port.postMessage(m, transfer);
  }
  private work(m: ToWorker, transfer: Transferable[] = []) {
    this.worker.postMessage(m, transfer);
  }
  private patch(p: Partial<EngineState>) {
    this.state = { ...this.state, ...p };
    this.events.emit('state', this.state);
  }
  on<K extends keyof EngineEvents>(type: K, fn: (e: EngineEvents[K]) => void) {
    return this.events.on(type, fn);
  }

  // ---- 來自音訊執行緒 ----
  private fromPlayer(m: FromPlayer) {
    if (m.t === 'mark') {
      this.time.push(m.mark);
      this.mics.setMarks(this.time.list, m.mark);
      if (m.reason === 'tune') return;
      const reason = m.reason,
        from = m.from ?? m.mark.pos,
        to = m.mark.pos,
        wait = Math.max(0, (m.mark.at - this.now()) * 1000),
        id = setTimeout(() => {
          this.timers.delete(id);
          this.events.emit('jump', { from, to, reason });
        }, wait);
      this.timers.add(id);
    } else if (m.t === 'buffer') this.patch({ buffering: m.on });
    else if (m.t === 'ended') {
      const id = setTimeout(() => {
        this.timers.delete(id);
        this.events.emit('ended', {});
      }, this.roundTrip() + 200);
      this.timers.add(id);
    } // 最後一個音還在路上
  }
  private fromWorker(m: FromWorker) {
    if (m.t === 'pitch') this.events.emit('pitch', { part: m.part, frames: m.frames, local: true });
    else if (m.t === 'live') this.events.emit('live', { score: m.score, local: true });
    else if (m.t === 'level') this.events.emit('level', { mic: m.mic, db: m.db, midi: m.midi });
    else if (m.t === 'ready') this.patch({ scoring: m.wasm });
    else if (m.t === 'finished') this.jobs.get(m.id)?.(m.results);
    else if (m.t === 'voices') this.jobs.get(m.id)?.(m.list);
    else if (m.t === 'calibrated') this.jobs.get(m.id)?.(m.result);
  }
  /** 請 Worker 做一件事並等結果；Worker 載入失敗或太久沒有回答時得到 null。 */
  private ask<T>(m: (id: number) => ToWorker, ms: number): Promise<T | null> {
    if (this.deaf || this.dead) return Promise.resolve(null);
    const id = ++this.serial;
    return new Promise((ok) => {
      const late = setTimeout(() => {
          console.error('[stage] analysis worker did not answer');
          done(null);
        }, ms),
        done = (v: unknown) => {
          clearTimeout(late);
          this.jobs.delete(id);
          ok(v as T | null);
        };
      this.jobs.set(id, done);
      this.work(m(id));
    });
  }

  // ---- 時鐘 ----
  /** 校正量到、但瀏覽器不知道的延遲（秒），例如電視。歌詞與影片也跟著晚這麼多。 */
  private hidden() {
    const c = this.micOpts.roundTripMs;
    if (c === null) return 0;
    const ms = c - this.estimate();
    return ms > 30 ? Math.min(ms, 400) / 1000 : 0;
  }
  /** 喇叭此刻播出的 context 時間（秒）。 */
  private now(): number {
    return this.device() - this.hidden();
  }
  private device(): number {
    const c = this.ctx;
    if (c.state !== 'running') {
      this.heard.reset();
      return c.currentTime;
    }
    const s = c.getOutputTimestamp?.();
    return this.heard.sample(
      performance.now(),
      c.currentTime,
      c.outputLatency || c.baseLatency || 0,
      s?.contextTime,
      s?.performanceTime,
    );
  }
  position() {
    return this.time.position(this.now());
  }
  get playing() {
    return this.time.rate(this.now()) > 0;
  }
  /** 唱出的聲音與當時聽到的伴奏相差多少毫秒。已校正就用校正值，否則用瀏覽器回報值估計。 */
  roundTrip() {
    return this.micOpts.roundTripMs ?? this.estimate();
  }
  private estimate() {
    return (
      ((this.ctx.outputLatency || this.ctx.baseLatency || 0.02) + this.mics.inputLatency() + 0.01) *
      1000
    );
  }
  private options() {
    if (!this.mics) return;
    const bleed =
      this.micOpts.cancelBleed &&
      (this.mics.states.some((s) => s.status === 'on') ||
        (this.streams > 0 && !!this.source?.opts.shared));
    this.mics.setTiming(this.roundTrip() / 1000, this.shifted);
    this.work({
      t: 'options',
      rt: this.roundTrip() / 1000,
      bleed,
      fill: this.tune.fillIn,
      fillTo: Math.max(0.6, this.tune.mix.instrumental) * this.gains[1],
    });
    this.play({ t: 'tap', on: bleed });
  }

  // ---- 歌曲 ----
  async load(src: SongSource, opts: LoadOptions): Promise<void> {
    this.unload();
    this.speak();
    const abort = (this.abort = new AbortController()),
      stems = pickStems(src.song),
      { signal } = abort;
    this.patch({ status: 'loading', loaded: 0, buffering: false });
    const solo = stems && soloStem(src.song, this.tune.voice);
    if (solo) stems[1] = solo;
    if (!stems) {
      this.patch({ status: 'failed' });
      throw new Error('no stems');
    }
    const source: NonNullable<typeof this.source> = (this.source = { src, opts, up: false });
    this.shifted = 0;
    this.singers = opts.singers;
    await this.ready;
    if (signal.aborted) return;
    source.up = true;
    this.setSingers(this.singers, source.src.chart);
    const list = stems
      .map((a, slot) => ({ a, slot }))
      .filter((x): x is { a: Asset; slot: number } => !!x.a);
    this.gains = stems.map(linear) as [number, number, number];
    this.lead = { path: stems[1]?.path ?? null, busy: !!stems[1], off: false, swap: null };
    this.play({ t: 'open', stems: 3, frames: Math.round((src.song.duration_ms / 1000) * SR) });
    for (const [i, a] of stems.entries()) if (!a) this.play({ t: 'end', stem: i, frames: 0 });
    this.mixer();
    this.options();
    this.play({ t: 'tune', rate: this.tune.rate, key: this.tune.key });
    this.play({ t: 'loop', loop: this.tune.loop });
    if (opts.startMs) this.play({ t: 'seek', pos: opts.startMs });
    const need = Math.round((((opts.startMs ?? 0) + 1500) / 1000) * SR),
      have = list.map(() => 0),
      part = list.map(() => 0);
    await new Promise<void>((ok, bad) => {
      signal.addEventListener('abort', () => ok(), { once: true });
      const check = () => {
          if (have.every((h) => h >= need)) ready();
        },
        ready = () => {
          if (!signal.aborted && this.state.status === 'loading') {
            this.patch({ status: 'ready' });
            if (this.tune.playing) this.play({ t: 'play' });
          }
          ok();
        };
      list.forEach(({ a, slot }, i) => {
        decodeStem(
          fileUrl(src.song.id, a.path),
          this.ctx,
          {
            pcm: (index, data, upto) => {
              if (signal.aborted) return;
              this.play({ t: 'pcm', stem: slot, index, data, upto }, [data.buffer]);
              have[i] = upto;
              check();
            },
            end: (frames) => {
              if (signal.aborted) return;
              this.play({ t: 'end', stem: slot, frames });
              have[i] = Infinity;
              check();
              if (slot === 1) {
                this.lead.busy = false;
                this.voice();
              }
            },
            progress: (r) => {
              if (signal.aborted) return;
              part[i] = r;
              this.patch({ loaded: part.reduce((x, y) => x + y, 0) / part.length });
            },
          },
          signal,
        ).catch((e: Error) => {
          if (signal.aborted) return;
          console.error('[stage] stem', a.path, e);
          abort.abort();
          this.play({ t: 'pause' });
          this.patch({ status: 'failed', buffering: false });
          bad(e);
        });
      });
    });
  }
  setSingers(
    singers: Singer[],
    chart: Chart | null,
    o: { keep?: boolean; scoring?: boolean; shared?: boolean } = {},
  ) {
    const source = this.source;
    if (!source) return;
    const keep = !!o.keep,
      opts = (source.opts = {
        ...source.opts,
        scoring: o.scoring ?? source.opts.scoring,
        shared: o.shared ?? source.opts.shared,
      }),
      src = (source.src = { ...source.src, chart });
    this.singers = singers;
    if (!source.up) return;
    const voices: Voice[] = singers
      .filter((s) => s.source !== 'remote')
      .map((s) => ({
        who: singerKey(s),
        part: s.part,
        scorePart: s.scorePart,
        mic: s.source === 'local' ? (s.mic ?? null) : null,
      }));
    if (!keep) this.shifted = 0;
    this.songFx(chart);
    this.options();
    this.work({
      t: 'load',
      chart,
      f0: src.f0 ?? null,
      voices,
      remote: singers.filter((s) => s.source === 'remote').map((s) => s.part),
      key: this.tune.key,
      rate: this.tune.rate,
      difficulty: opts.difficulty,
      scoring: opts.scoring !== false,
      shared: !!opts.shared,
      keep,
    });
  }
  unload() {
    this.setRecorded([], []);
    this.source = null;
    this.lead.swap?.abort();
    this.lead = { path: null, busy: false, off: false, swap: null };
    this.abort?.abort();
    this.abort = null;
    for (const t of this.timers) clearTimeout(t);
    this.timers.clear();
    this.play({ t: 'close' });
    this.time.clear();
    this.mics.setMarks([], null);
    this.guide = null;
    this.patch({ status: 'empty', loaded: 0, buffering: false });
  }

  // ---- 控制 ----
  setTune(p: Partial<Tune>) {
    const old = this.tune,
      t = (this.tune = { ...old, ...p });
    if (t.key !== old.key || t.rate !== old.rate) {
      this.play({ t: 'tune', key: t.key, rate: t.rate });
      this.work({ t: 'tune', key: t.key, rate: t.rate });
      this.mics.setTune(t.key, t.rate);
    }
    if (JSON.stringify(t.loop) !== JSON.stringify(old.loop)) this.play({ t: 'loop', loop: t.loop });
    if (t.voice !== old.voice) this.voice();
    if (p.mix) this.mixer();
    if (p.mix || t.fillIn !== old.fillIn) this.options();
    if (t.playing !== old.playing && this.state.status === 'ready')
      this.play({ t: t.playing ? 'play' : 'pause' });
  }
  /** 換成只播一個人（或換回來）：先靜音，把主唱那一軌的內容換掉，再恢復音量。伴奏不中斷。 */
  private voice() {
    const song = this.source?.src.song,
      now = this.lead;
    if (!song || !now.path) return;
    const a = soloStem(song, this.tune.voice) ?? pickStems(song)?.[1];
    if (!a) return;
    if (a.path === now.path) {
      if (!now.swap) now.off = false;
      this.mixer();
      return;
    }
    now.off = true;
    this.mixer();
    if (now.busy) return; // 讀完後會再來一次
    now.swap?.abort();
    const swap = (now.swap = new AbortController()),
      { signal } = swap;
    now.path = a.path;
    decodeStem(
      fileUrl(song.id, a.path),
      this.ctx,
      {
        pcm: (index, data) => {
          if (!signal.aborted)
            this.play({ t: 'pcm', stem: 1, index, data, upto: Infinity }, [data.buffer]);
        },
        progress: () => {},
        end: () => {
          if (signal.aborted) return;
          this.gains[1] = linear(a);
          now.off = false;
          now.swap = null;
          this.mixer();
          this.options();
        },
      },
      signal,
    ).catch((e: Error) => {
      if (!signal.aborted) console.error('[stage] guide', a.path, e);
    });
  }
  private mixer() {
    const m: Mix = this.tune.mix,
      solo = this.source && soloStem(this.source.src.song, this.tune.voice);
    this.play({
      t: 'gain',
      g: [
        m.instrumental * this.gains[0],
        this.lead.off ? 0 : (this.guide ?? m.lead) * this.gains[1],
        solo ? 0 : m.backing * this.gains[2],
      ],
    });
    this.mics.setLevel(m.mic);
    this.chorus.gain.setTargetAtTime(m.mic, this.ctx.currentTime, 0.03);
  }
  setOffset(ms: number) {
    this.shifted = ms;
    this.work({ t: 'shift', ms });
    this.mics.setTiming(this.roundTrip() / 1000, ms);
  }
  seek(ms: number) {
    this.play({ t: 'seek', pos: ms });
  }
  setGuide(level: number | null) {
    this.guide = level;
    this.mixer();
  }
  /** 喇叭裝置；瀏覽器不支援時忽略。 */
  async setOutput(id: string | null | undefined) {
    const c = this.ctx as AudioContext & { setSinkId?(id: string): Promise<void> };
    await c.setSinkId?.(id ?? '').catch((e) => console.warn('[stage] output device', e));
  }
  private loud = 1;
  private hushed = false;
  setMaster(v: number) {
    this.loud = v;
    if (!this.hushed) this.master.gain.setTargetAtTime(v, this.ctx.currentTime, 0.03);
  }
  async hush(ms: number) {
    if (this.hushed || this.dead) return;
    this.hushed = true;
    const g = this.master.gain,
      at = this.ctx.currentTime,
      v = g.value;
    g.cancelScheduledValues(at);
    g.setValueAtTime(v, at);
    g.linearRampToValueAtTime(0, at + ms / 1000);
    await new Promise((r) => setTimeout(r, ms + 20));
  }
  private speak() {
    if (!this.hushed) return;
    this.hushed = false;
    const g = this.master.gain;
    g.cancelScheduledValues(this.ctx.currentTime);
    g.setTargetAtTime(this.loud, this.ctx.currentTime, 0.01);
  }
  async unlock() {
    await this.ctx.resume().catch(() => {});
    return this.ctx.state === 'running';
  }
  finish(): Promise<{ singer: Singer; score: ScoreResult }[]> {
    return this.ask<{ who: string; score: ScoreResult }[]>(
      (id) => ({ t: 'finish', id }),
      FINISH_MS,
    ).then((r) =>
      (r ?? []).flatMap((x) => {
        const singer = this.singers.find((s) => singerKey(s) === x.who);
        return singer ? [{ singer, score: x.score }] : [];
      }),
    );
  }

  setRecorded(mics: Recorded[], people: string[]) {
    this.work({ t: 'record', mics, people });
  }
  voices(): Promise<Voiced[]> {
    return this.ask<Voiced[]>((id) => ({ t: 'voices', id }), FINISH_MS).then((r) => r ?? []);
  }

  // ---- 麥克風 ----
  get micOptions() {
    return this.micOpts;
  }
  /** 房間的防嘯叫設定。 */
  setGuard(room: boolean | null) {
    this.mics.setGuard(room);
  }
  setMicFx(index: number, fx: VoiceFx) {
    this.micOpts = {
      ...this.micOpts,
      mics: this.micOpts.mics.map((m, i) => (i === index ? { ...m, fx } : m)),
    };
    this.mics.setFx(index, fx);
  }
  /** 修音與和聲跟著每位歌手自己要唱的旋律；對唱時不會被拉到對方的音。 */
  private songFx(chart: Chart | null) {
    const song = this.source?.src.song,
      base = { key: song?.musical_key ?? null, bpm: song?.bpm ?? null },
      all = chart?.notes.length ? JSON.stringify(chart) : null,
      songs = this.micOpts.mics.map(() => ({ ...base, chart: all }));
    if (chart && all)
      for (const s of this.singers)
        if (s.source === 'local' && s.mic !== undefined && s.scorePart !== 'all') {
          const own = chart.notes.filter((n) => n.part === s.scorePart || n.part === 'all');
          if (own.length)
            songs[s.mic] = { ...base, chart: JSON.stringify({ ...chart, notes: own }) };
        }
    this.mics.setSongs(songs);
    this.chartNow = chart;
  }
  async setMics(o: MicOptions) {
    const more = o.mics.length !== this.micOpts.mics.length;
    this.micOpts = o;
    if (more) this.songFx(this.chartNow);
    await this.ready;
    this.options();
    await this.mics.apply(o);
    this.options();
  }
  /** 加上效果的本機麥克風，給 WebRTC 傳送。 */
  micStream(index = 0) {
    return this.mics.stream(index);
  }
  /** 從喇叭播放測試音並用麥克風收回，量出來回延遲。 */
  calibrate(mic = 0): Promise<Calibration> {
    const c = chirp(SR),
      b = this.ctx.createBuffer(1, c.length, SR);
    b.copyToChannel(c as Float32Array<ArrayBuffer>, 0);
    const t0 = this.ctx.currentTime + 0.4,
      clicks = Array.from({ length: 8 }, (_, i) => t0 + i * 0.7);
    for (const at of clicks) {
      const s = this.ctx.createBufferSource();
      s.buffer = b;
      s.connect(this.ctx.destination);
      s.start(at);
    }
    return this.ask<Calibration>(
      (id) => ({ t: 'calibrate', id, mic, clicks, until: clicks[7] + 0.75 }),
      12_000,
    ).then((r) => r ?? { roundTripMs: 0, confidence: 0 });
  }

  // ---- 遠端歌手與線上同步 ----
  pushPitch(part: Part, frames: PitchFrame[]) {
    if (frames.some((f) => f.midi != null)) this.work({ t: 'voiced', part, at: performance.now() });
    this.events.emit('pitch', { part, frames, local: false });
  }
  pushLive(score: LiveScore) {
    this.events.emit('live', { score, local: false });
  }
  /** 其他人的歌聲接到這裡，音量跟著混音的麥克風走。延遲補償由 WebRTC 端處理。 */
  audio() {
    return { context: this.ctx, destination: this.chorus as AudioNode };
  }
  /** 把外部音訊（例如手機麥克風的 WebRTC 串流）當成一支麥克風來偵測音高與評分。`latencyMs` 為開口到抵達這裡的時間。回傳移除函式。 */
  async addMicStream(index: number, stream: MediaStream, latencyMs: () => number) {
    await this.ready;
    const source = this.ctx.createMediaStreamSource(stream),
      tap = new AudioWorkletNode(this.ctx, 'kara-mic', {
        numberOfInputs: 1,
        numberOfOutputs: 0,
        channelCount: 1,
        channelCountMode: 'explicit',
      }),
      ch = new MessageChannel(),
      el = new Audio();
    el.srcObject = stream;
    el.muted = true;
    void el.play().catch(() => {}); // Chromium 需要有元素在播放，遠端串流才會有聲音
    source.connect(tap);
    tap.port.postMessage({ port: ch.port1 }, [ch.port1]);
    this.work({ t: 'mic', index, port: ch.port2 }, [ch.port2]);
    const tell = () =>
      this.work({
        t: 'mic-delay',
        index,
        rt:
          latencyMs() / 1000 +
          (this.ctx.outputLatency || this.ctx.baseLatency || 0.02) +
          this.hidden(),
      });
    tell();
    const id = setInterval(tell, 2000);
    this.streams++;
    this.options();
    return () => {
      clearInterval(id);
      this.streams--;
      this.options();
      this.work({ t: 'unmic', index });
      tap.port.postMessage({ stop: true });
      source.disconnect();
      el.srcObject = null;
    };
  }
  setPlaybackDelay(ms: number) {
    this.delay = Math.max(0, ms);
  }
  /** 跟隨外部時鐘（線上房間）。傳入回傳目標位置的函式；null 為自己當時鐘。 */
  follow(clock: (() => number) | null) {
    this.clock = clock;
    clearInterval(this.follower);
    if (!clock) {
      this.setSlew(1);
      return;
    }
    this.follower = setInterval(() => {
      if (!this.playing || this.state.status !== 'ready' || this.tune.loop) return;
      const want = clock() - this.delay * this.tune.rate;
      if (want < 0) return;
      const r = followClock(want - this.position(), this.slew !== 1);
      if (r.jump) {
        this.setSlew(1);
        this.seek(want + (this.tune.rate !== 1 || this.tune.key ? 260 : 20) * this.tune.rate);
      } else this.setSlew(r.slew);
    }, 700);
  }
  get following() {
    return !!this.clock;
  }
  private setSlew(k: number) {
    if (k !== this.slew) {
      this.slew = k;
      this.play({ t: 'slew', k });
    }
  }

  dispose() {
    this.dead = true;
    for (const done of [...this.jobs.values()]) done(null);
    this.unload();
    clearInterval(this.follower);
    this.mics.dispose();
    this.worker.terminate();
    this.events.clear();
    void this.ctx.close().catch(() => {});
  }
}
