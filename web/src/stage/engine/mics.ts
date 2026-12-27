import type { MicConfig, MonitorMode, VoiceFx } from '@/lib/api/types';
import { DEFAULT_FX, fullFx } from '@/lib/ui/voice-fx/fx';
import type { MicState } from './types';
import type { Mark } from './clock';
import { BasicVoice, KaraVoice, type Voice, type VoiceSong } from './voice';

/** 這台裝置的麥克風設定，存在本機（每台裝置接的麥克風不同）。 */
export type MicSetup = {
  deviceId: string;
  label: string;
  channel: number;
  gainDb: number;
  /** 瀏覽器內建的回音消除會破壞歌聲音質，喇叭離麥克風很近時才需要。 */
  echoCancellation: boolean;
  noiseSuppression: boolean;
  autoGainControl: boolean;
  fx: VoiceFx;
  /** 裝置代碼來自伺服器設定，這個瀏覽器不一定認得。 */
  foreign?: boolean;
};
/** 伺服器的裝置代碼在瀏覽器裡通常找不到：先用名稱比對，第一支麥克風再退回瀏覽器預設的輸入。null＝找不到。 */
export function matchDevice(
  m: Pick<MicSetup, 'deviceId' | 'label' | 'channel' | 'foreign'>,
  index: number,
  devices: { id: string; label: string }[],
): { deviceId: string; channel: number } | null {
  if (!m.foreign || !m.deviceId || devices.some((d) => d.id === m.deviceId))
    return { deviceId: m.deviceId, channel: m.channel };
  const name = m.label.trim().toLowerCase(),
    hit =
      name.length > 3
        ? devices.find(
            (d) =>
              d.label &&
              (d.label.toLowerCase().includes(name) || name.includes(d.label.toLowerCase())),
          )
        : undefined;
  return hit
    ? { deviceId: hit.id, channel: m.channel }
    : index === 0
      ? { deviceId: '', channel: 0 }
      : null;
}
export type MicOptions = {
  mics: MicSetup[];
  /** hardware：介面直接監聽，這裡只播放殘響與回音。 */ monitor: MonitorMode;
  monitorLevel: number;
  cancelBleed: boolean;
  roundTripMs: number | null;
  /** 防嘯叫，null 為自動。 */ feedbackGuard: boolean | null;
};
/** 自動：聲音由這裡播出時開啟；從錄音介面直接監聽時不需要。房間的設定優先於這台裝置的設定。 */
export const guardOn = (o: Pick<MicOptions, 'monitor' | 'feedbackGuard'>, room: boolean | null) =>
  o.monitor !== 'off' && (room ?? o.feedbackGuard ?? o.monitor === 'software');
export const defaultMic = (): MicSetup => ({
  deviceId: '',
  label: '',
  channel: 0,
  gainDb: 0,
  echoCancellation: false,
  noiseSuppression: false,
  autoGainControl: false,
  fx: { ...DEFAULT_FX },
});
export const DEFAULT_MICS: MicOptions = {
  mics: [defaultMic()],
  monitor: 'off',
  monitorLevel: 0.7,
  cancelBleed: true,
  roundTripMs: null,
  feedbackGuard: null,
};
export const MAX_MICS = 4;
/** 系統設定裡的麥克風，換成這個瀏覽器用的格式。 */
export const serverMics = (list: MicConfig[]): MicSetup[] =>
  list.map((m) => ({
    ...defaultMic(),
    deviceId: m.device_id === 'default' ? '' : m.device_id,
    foreign: true,
    label: m.label,
    channel: m.channel,
    gainDb: m.gain_db,
    fx: fullFx(m.fx),
  }));
const KEY = 'kara_stage_mics';
export const savedMics = () => {
  try {
    return localStorage.getItem(KEY) !== null;
  } catch {
    return false;
  }
};
export function loadMics(): MicOptions {
  try {
    const s = JSON.parse(localStorage.getItem(KEY) ?? 'null') as
      (Partial<Omit<MicOptions, 'monitor'>> & { monitor?: MonitorMode | boolean }) | null;
    if (s)
      return {
        ...DEFAULT_MICS,
        ...s,
        monitor:
          typeof s.monitor === 'boolean' ? (s.monitor ? 'software' : 'off') : (s.monitor ?? 'off'),
        mics: (s.mics ?? [])
          .slice(0, MAX_MICS)
          .map((m) => ({ ...defaultMic(), ...m, fx: fullFx(m.fx) })),
      };
  } catch {
    /* 用預設 */
  }
  return structuredClone(DEFAULT_MICS);
}
export function saveMics(o: MicOptions) {
  try {
    localStorage.setItem(KEY, JSON.stringify(o));
  } catch {
    /* 私密瀏覽 */
  }
}

type Live = {
  key: string;
  stream: MediaStream;
  source: MediaStreamAudioSourceNode;
  gain: GainNode;
  tap: AudioWorkletNode;
  voice: Voice;
  send: { to: MediaStreamAudioDestinationNode; voice: Voice } | null;
  nodes: AudioNode[];
};
const captureKey = (m: MicSetup) =>
  [m.deviceId, m.channel, m.echoCancellation, m.noiseSuppression, m.autoGainControl].join('|');

/** 收音：getUserMedia → 選聲道 → 增益 → 取樣送 Worker（評分用原聲）；另一路加上效果後監聽或給 WebRTC。 */
export class Mics {
  states: MicState[] = [];
  private live = new Map<number, Live>();
  private bus: GainNode;
  private opts: MicOptions = { ...DEFAULT_MICS, mics: [] };
  private level = 1;
  private guard: boolean | null = null;
  private job = 0;
  private wasm: WebAssembly.Module | null = null;
  private broken = false;
  private songs: VoiceSong[] = [];
  private none: VoiceSong = { chart: null, key: null, bpm: null };
  private tune = { key: 0, rate: 1 };
  private time = { rt: 0.05, shift: 0 };
  private past: readonly Mark[] = [];
  constructor(
    private ctx: AudioContext,
    private connect: (index: number, port: MessagePort) => void,
    private drop: (index: number) => void,
    private changed: () => void,
    private module: Promise<WebAssembly.Module | null>,
  ) {
    this.bus = ctx.createGain();
    this.bus.gain.value = 0;
    this.bus.connect(ctx.destination);
    navigator.mediaDevices?.addEventListener?.('devicechange', this.replug);
  }
  private replug = () => {
    if (this.states.some((s) => s.status === 'missing' || s.status === 'failed'))
      void this.apply(this.opts, true);
  };
  /** 房間混音中的麥克風音量，只影響監聽。 */
  setLevel(v: number) {
    this.level = v;
    this.monitor();
  }
  /** 房間的防嘯叫設定，null 為未指定。 */
  setGuard(room: boolean | null) {
    this.guard = room;
    this.monitor();
  }
  private monitor() {
    const t = this.ctx.currentTime,
      m = this.opts.monitor,
      g = this.opts.monitorLevel * this.level;
    this.bus.gain.setTargetAtTime(m === 'off' ? 0 : g, t, 0.02);
    for (const l of this.live.values()) {
      l.voice.wetOnly(m === 'hardware');
      l.voice.active(m !== 'off');
      l.voice.guard(guardOn(this.opts, this.guard));
    }
  }
  /** 語音模組中途停止時換成 WebAudio 節點，聲音不中斷太久。 */
  private make(i: number, fx: VoiceFx, howl?: (active: boolean) => void): Voice {
    const v: Voice = this.wasm
      ? new KaraVoice(
          this.ctx,
          this.wasm,
          () => {
            if (!this.wasm) return;
            this.wasm = null;
            this.broken = true;
            void this.apply(this.opts, true);
          },
          howl,
        )
      : new BasicVoice(this.ctx);
    v.song(this.songs[i] ?? this.none);
    v.key(this.tune.key, this.tune.rate);
    v.timing(this.time.rt, this.time.shift);
    v.marks(this.past, true);
    v.set(fx);
    return v;
  }
  private *all(): Generator<[number, Voice]> {
    for (const [i, l] of this.live) {
      yield [i, l.voice];
      if (l.send) yield [i, l.send.voice];
    }
  }
  get full() {
    return this.wasm !== null;
  }
  /** 每支麥克風要唱的旋律（修音與和聲用）、調與速度。 */
  setSongs(songs: VoiceSong[]) {
    this.songs = songs;
    for (const [i, v] of this.all()) v.song(songs[i] ?? this.none);
  }
  setTune(key: number, rate: number) {
    this.tune = { key, rate };
    for (const [, v] of this.all()) v.key(key, rate);
  }
  /** 來回延遲（秒）與歌詞位移（毫秒）。 */
  setTiming(rt: number, shift: number) {
    if (Math.abs(rt - this.time.rt) < 0.002 && shift === this.time.shift) return;
    this.time = { rt, shift };
    for (const [, v] of this.all()) v.timing(rt, shift);
  }
  setMarks(m: readonly Mark[], fresh: Mark | null) {
    this.past = m;
    for (const [, v] of this.all()) v.marks(fresh ? [fresh] : m, !fresh);
  }
  /** 供量測：每支麥克風的效果處理器有沒有漏掉區塊。 */
  stats() {
    return Promise.all(
      [...this.live.values()].map((l) => (l.voice instanceof KaraVoice ? l.voice.stats() : null)),
    );
  }
  /** 改效果，立即生效。 */
  setFx(i: number, fx: VoiceFx) {
    const m = this.opts.mics[i];
    if (m)
      this.opts = {
        ...this.opts,
        mics: this.opts.mics.map((x, k) => (k === i ? { ...x, fx } : x)),
      };
    const l = this.live.get(i);
    l?.voice.set(fx);
    l?.send?.voice.set(fx);
  }
  async apply(opts: MicOptions, retry = false): Promise<void> {
    this.opts = opts;
    this.monitor();
    const job = ++this.job;
    if (!this.wasm && !this.broken) {
      const m = await this.module;
      if (job !== this.job) return;
      if (m) this.wasm = m;
      else this.broken = true;
    }
    const want = opts.mics.slice(0, MAX_MICS);
    for (const i of [...this.live.keys()])
      if (!want[i] || captureKey(want[i]) !== this.live.get(i)!.key || retry) this.close(i);
    const before = this.states;
    this.states = want.map((m, index) => ({
      index,
      label: m.label,
      status: this.live.has(index) ? 'on' : (before[index]?.status ?? 'off'),
      feedback: this.live.has(index) && before[index]?.feedback,
    }));
    this.changed();
    for (let i = 0; i < want.length; i++) {
      const cur = this.live.get(i);
      if (cur) {
        cur.gain.gain.setTargetAtTime(10 ** (want[i].gainDb / 20), this.ctx.currentTime, 0.02);
        cur.voice.set(want[i].fx);
        cur.send?.voice.set(want[i].fx);
        continue;
      }
      this.set(i, 'starting');
      const ok = await this.open(i, want[i], job).catch(
        (e: DOMException) =>
          (['NotAllowedError', 'SecurityError'].includes(e.name)
            ? 'denied'
            : ['NotFoundError', 'OverconstrainedError'].includes(e.name)
              ? 'missing'
              : 'failed') as MicState['status'],
      );
      if (job !== this.job || !ok) return;
      this.set(i, ok);
    }
  }
  private set(i: number, status: MicState['status'], label?: string) {
    const s = this.states[i];
    if (!s) return;
    this.states = this.states.map((x) =>
      x.index === i
        ? { ...x, status, label: label ?? x.label, feedback: status === 'on' && x.feedback }
        : x,
    );
    this.changed();
  }
  private howl(i: number, feedback: boolean) {
    this.states = this.states.map((x) => (x.index === i ? { ...x, feedback } : x));
    this.changed();
  }
  /** 開啟一支麥克風。等待授權時設定又變了或已經離開舞台：立刻停掉，回傳 null。 */
  private async open(i: number, set: MicSetup, job: number): Promise<MicState['status'] | null> {
    // 不是 HTTPS 也不是本機時，瀏覽器不提供 mediaDevices
    if (!navigator.mediaDevices?.getUserMedia) return 'denied';
    const { ctx } = this;
    const dev = matchDevice(set, i, set.foreign ? await micDevices() : []);
    if (!dev) return 'missing';
    const m = { ...set, ...dev };
    const stream = await navigator.mediaDevices.getUserMedia({
      audio: {
        ...(m.deviceId ? { deviceId: { exact: m.deviceId } } : {}),
        echoCancellation: m.echoCancellation,
        noiseSuppression: m.noiseSuppression,
        autoGainControl: m.autoGainControl,
        ...(m.channel ? { channelCount: { ideal: m.channel + 1 } } : {}),
      },
    });
    if (job !== this.job) {
      for (const t of stream.getTracks()) t.stop();
      return null;
    }
    const track = stream.getAudioTracks()[0],
      source = ctx.createMediaStreamSource(stream),
      gain = ctx.createGain(),
      tap = new AudioWorkletNode(ctx, 'kara-mic', {
        numberOfInputs: 1,
        numberOfOutputs: 0,
        channelCount: 1,
        channelCountMode: 'explicit',
      }),
      nodes: AudioNode[] = [];
    gain.gain.value = 10 ** (m.gainDb / 20);
    gain.channelCount = 1;
    gain.channelCountMode = 'explicit';
    if (m.channel > 0) {
      const split = ctx.createChannelSplitter(m.channel + 1);
      source.connect(split);
      split.connect(gain, m.channel);
      nodes.push(split);
    } else source.connect(gain);
    const voice = this.make(i, this.opts.mics[i]?.fx ?? m.fx, (on) => {
      if (this.live.get(i)?.voice === voice) this.howl(i, on);
    });
    voice.guard(guardOn(this.opts, this.guard));
    voice.wetOnly(this.opts.monitor === 'hardware');
    voice.active(this.opts.monitor !== 'off');
    gain.connect(voice.input);
    voice.output.connect(this.bus);
    gain.connect(tap);
    const ch = new MessageChannel();
    tap.port.postMessage({ port: ch.port1 }, [ch.port1]);
    this.connect(i, ch.port2);
    track.onended = () => {
      this.close(i);
      this.set(i, 'missing');
    };
    this.live.set(i, { key: captureKey(set), stream, source, gain, tap, voice, send: null, nodes });
    this.set(i, 'on', track.label);
    return 'on';
  }
  /** 加上效果的麥克風串流，給 WebRTC 傳送。 */
  stream(i: number): MediaStream | null {
    const l = this.live.get(i);
    if (!l) return null;
    if (!l.send) {
      const to = this.ctx.createMediaStreamDestination(),
        voice = this.make(i, this.opts.mics[i]?.fx ?? defaultMic().fx);
      l.gain.connect(voice.input);
      voice.output.connect(to);
      l.send = { to, voice };
    }
    return l.send.to.stream;
  }
  /** 瀏覽器回報的收音延遲（秒）。 */
  inputLatency(): number {
    for (const l of this.live.values()) {
      const s = l.stream.getAudioTracks()[0]?.getSettings() as MediaTrackSettings & {
        latency?: number;
      };
      if (s?.latency) return s.latency;
    }
    return 0.01;
  }
  private close(i: number) {
    const l = this.live.get(i);
    if (!l) return;
    this.live.delete(i);
    this.drop(i);
    l.stream.getTracks().forEach((t) => {
      t.onended = null;
      t.stop();
    });
    l.tap.port.postMessage({ stop: true });
    l.voice.dispose();
    l.send?.voice.dispose();
    for (const n of [l.source, l.gain, l.tap, ...l.nodes]) n.disconnect();
  }
  dispose() {
    this.job++;
    navigator.mediaDevices?.removeEventListener?.('devicechange', this.replug);
    for (const i of [...this.live.keys()]) this.close(i);
    this.states = [];
  }
}
export async function micDevices(): Promise<{ id: string; label: string }[]> {
  const l = (await navigator.mediaDevices?.enumerateDevices?.()) ?? [];
  return l
    .filter((d) => d.kind === 'audioinput' && d.deviceId !== 'communications')
    .map((d) => ({ id: d.deviceId === 'default' ? '' : d.deviceId, label: d.label }));
}
