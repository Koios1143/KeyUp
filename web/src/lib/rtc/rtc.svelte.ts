import { untrack } from 'svelte';
import type {
  ClientKind,
  ClientMessage,
  LiveScore,
  Part,
  PitchFrame,
  Profile,
  Room,
} from '../api/types';
import {
  MAX_DELAY_MS,
  isPerformer,
  isTogether,
  oneWayMs,
  planFor,
  settle,
  singersOf,
  singingMode,
  type Settle,
} from './delays';
import { Mic, listMics, micError, type MicError } from './mic';
import { Peer, type PeerState } from './peer';
import { quality, type Quality } from './stats';
import { accepts, inside, isFull, isOnline, mayHear, micTarget, wantedPeers } from './topology';
import { Voices } from './voices';
import { packPitch, parseSignal, type Ask, type PeerData, type Signal } from './wire';

/** 與房間連線的介面。正式環境接 socket，測試時可換掉。 */
export interface Link {
  room(): Room | null;
  me(): string | null;
  online(): boolean;
  /** 這個房間要用的 ICE 伺服器 */ ice(): RTCIceServer[];
  /** 伺服器時間，毫秒。 */
  now(): number;
  send(m: ClientMessage): void;
  onSignal(fn: (from: string, data: string) => void): () => void;
  /** 以另一種身分重新加入同一個房間。 */
  become(kind: ClientKind): void;
  /** 主持人剛把我靜音。 */
  silenced?(): void;
  /** 舞台不見了，手機麥克風已關閉。 */
  stageGone?(): void;
  /** 主機用內建音訊播放時，手機麥克風直接送到主機，不經過瀏覽器之間的連線。 */
  direct?: {
    on(): boolean;
    open(o: { stream: MediaStream; onstate: (s: DirectState) => void }): { close(): void };
  };
}
/** 直接送到主機的手機麥克風。`latencyMs` 是從手機麥克風到主機混音，不含喇叭。 */
export type DirectState = {
  phase: 'connecting' | 'live' | 'reconnecting' | 'closed';
  error: string | null;
  latencyMs: number | null;
  weak: boolean;
  muted: boolean;
};
/** 舞台引擎提供的掛鉤。全部可省略。 */
export interface EngineHook {
  /** 伴奏與畫面要比房間時鐘晚多少真實毫秒。引擎自行平滑過渡。 */
  setPlaybackDelay?(ms: number): void;
  /** 此刻聽到的歌曲位置（已扣輸出延遲）。用來替歌聲標記時間。 */
  position?(): number;
  /** 讓其他人的歌聲走同一條輸出。 */
  audio?(): { context: AudioContext; destination: AudioNode } | null;
  /** 引擎自己開的麥克風。提供後就不會再開一次。 */
  micStream?(): MediaStream | null;
}
export type MicState = 'off' | 'asking' | 'on' | 'error';
export type PeerView = {
  id: string;
  profile: Profile | null;
  /** phone 是手機麥克風，只供評分與錄音，預設不播出 */ source: 'singer' | 'phone';
  state: PeerState;
  quality: Quality;
  rttMs: number | null;
  /** 對方開口到我聽見 */ latencyMs: number | null;
  loss: number | null;
  relay: boolean;
  level: number;
  muted: boolean;
  audible: boolean;
  /** 歌聲比我的伴奏晚多少 */ late: number;
};
export type PhoneMic = {
  memberId: string;
  profile: Profile | null;
  stream: MediaStream;
  /** 評分時要把音高往前移的時間 */ latencyMs: () => number;
};
type Entry = {
  peer: Peer;
  view: PeerView;
  theirDelay: number;
  capture: number;
  latency: number | null;
  heard: number | null;
  stateAt: number;
};

const TICK_MS = 1000,
  METER_MS = 80,
  TELL_MS = 3000,
  REPORT_MS = 5000,
  FAR_MS = 2000,
  GONE_MS = 5000;
const stored = <T>(k: string, d: T): T => {
  try {
    const x = localStorage.getItem(k);
    return x === null ? d : (JSON.parse(x) as T);
  } catch {
    return d;
  }
};
const store = (k: string, v: unknown) => {
  try {
    localStorage.setItem(k, JSON.stringify(v));
  } catch {
    /* 私密瀏覽 */
  }
};

/** 靜音狀態跟著分頁：重新整理後不會自己打開。`host` 代表是主持人關的。 */
const MUTED = 'kara_voice_muted',
  wasMuted = () => {
    try {
      return sessionStorage.getItem(MUTED);
    } catch {
      return null;
    }
  },
  keepMuted = (v: 'me' | 'host' | null) => {
    try {
      if (v) sessionStorage.setItem(MUTED, v);
      else sessionStorage.removeItem(MUTED);
    } catch {
      /* 私密瀏覽 */
    }
  };

/** 通話、手機麥克風、歌聲對齊。全站只有一個，換頁不會中斷。 */
export class Rtc {
  peers = $state<PeerView[]>([]);
  mic = $state<MicState>('off');
  micError = $state<MicError | null>(null);
  muted = $state(wasMuted() !== null);
  /** 主持人把我靜音；自己取消靜音後解除 */ silenced = $state(wasMuted() === 'host');
  level = $state(0);
  micLabel = $state('');
  micId = $state<string | null>(null);
  mics = $state.raw<{ id: string; label: string }[]>([]);
  /** 目前伴奏要晚多少。 */
  delay = $state(0);
  /** 其他人量到、從我開口到對方收到的時間（取最大值）。 */
  heardMs = $state<number | null>(null);
  /** 主持人請我開麥克風。只提示，不會自動開啟。 */
  asked = $state(false);
  /** 瀏覽器擋住聲音，需要使用者點一下。 */
  blocked = $state(false);
  phoneMics = $state.raw<PhoneMic[]>([]);
  volume = $state(stored('kara_voice_volume', 1));
  speakers = $state(stored('kara_voice_speakers', false));
  maxKbps = $state(stored('kara_voice_kbps', 128));
  use = $state({ call: false, phoneMic: false, stage: false });
  /** 旁觀時只聽這些人；null 是全部。 */
  hearing = $state.raw<string[] | null>(null);
  /** 旁觀時每位歌手要移幾個半音，才和我聽到的伴奏同一個 Key。 */
  shifts = $state.raw<Record<string, number>>({});
  readonly inCall = $derived.by(() => {
    const r = this.link.room(),
      me = this.link.me();
    return this.use.call && !!r && !!me && r.mode !== 'local' && inside(r, me);
  });
  readonly full = $derived.by(() => {
    const r = this.link.room(),
      me = this.link.me();
    return this.use.call && !!r && !!me && isFull(r, me);
  });
  /** 手機麥克風直接送到主機時的狀態；null 代表沒有使用這條路 */
  direct = $state.raw<DirectState | null>(null);
  /** 這個房間的手機麥克風要不要直接送到主機 */
  get directOn() {
    return !!this.link.direct?.on();
  }
  /** 手機麥克風的目的地；null 代表沒有開啟的舞台。 */
  readonly target = $derived.by(() => {
    const r = this.link.room(),
      me = this.link.me();
    return r && me ? (r.members.find((m) => m.id === micTarget(r, me)) ?? null) : null;
  });

  private entries = new Map<string, Entry>();
  private micDev = new Mic();
  private voices = new Voices();
  private engine: EngineHook | null = null;
  private unuse?: () => void;
  private settled: Settle = { delay: 0, lowSince: null };
  private part: Part | null = null;
  private me: string | null = null;
  private fresh = false;
  /** 剛送出、等伺服器回應的麥克風狀態 */ private told: { on: boolean; at: number } | null = null;
  private stops: (() => void)[] = [];
  private reported = { at: 0, ms: -1 };
  private pitchFns = new Set<(from: string | null, part: Part, f: PitchFrame[]) => void>();
  private liveFns = new Set<(from: string | null, s: LiveScore) => void>();
  private lastDirect = new Map<string, number>();
  private wake: WakeLockSentinel | null = null;
  private line: { close(): void } | null = null;
  private goneAt: number | null = null;
  /** 這次開麥克風以來接上過舞台 */ private met = false;

  constructor(private link: Link) {
    this.micDev.onchange = (t, err) => {
      if (t) t.enabled = !this.muted;
      for (const id of this.entries.keys()) this.feed(id);
      if (t && this.line) this.openLine();
      this.micLabel = this.micDev.label;
      this.micId = this.micDev.deviceId;
      if (err) {
        this.mic = 'error';
        this.micError = err;
        this.tellMic(false);
      }
    };
    this.micDev.ondevices = () => {
      void this.listMics();
    };
  }
  // ---- 開關 ----
  /** 直接送到主機時，不替手機麥克風建立瀏覽器之間的連線。 */
  private get using() {
    return { ...this.use, phoneMic: this.use.phoneMic && !this.directOn };
  }
  private trackFor(id: string) {
    return mayHear(this.link.room(), this.link.me(), id, this.using) ? this.micDev.track : null;
  }
  private feed(id: string) {
    void this.entries.get(id)?.peer.setTrack(this.trackFor(id));
  }
  private get busy() {
    return this.use.call || this.use.phoneMic || this.use.stage;
  }
  private start() {
    if (this.stops.length) return;
    this.stops.push(this.link.onSignal((from, data) => this.signal(from, data)));
    this.stops.push(
      $effect.root(() => {
        $effect(() => {
          const r = this.link.room(),
            me = this.link.me(),
            up = this.link.online(),
            want = up ? wantedPeers(r, me, this.using) : null,
            here = r?.members.filter((m) => m.connected).map((m) => m.id) ?? [];
          untrack(() => this.reconcile(r, me, want, here));
        });
      }),
    );
    const tick = setInterval(() => void this.tick(), TICK_MS),
      meter = setInterval(() => this.meters(), METER_MS),
      net = () => {
        for (const e of this.entries.values()) e.peer.restart();
      };
    addEventListener('online', net);
    const vis = () => {
      if (!document.hidden && this.use.phoneMic && this.mic === 'on') void this.lockScreen();
    };
    document.addEventListener('visibilitychange', vis);
    this.stops.push(() => {
      clearInterval(tick);
      clearInterval(meter);
      removeEventListener('online', net);
      document.removeEventListener('visibilitychange', vis);
    });
  }
  private stop() {
    if (this.busy) return;
    this.unrelay(this.relayed);
    this.relayed = null;
    for (const s of this.stops.splice(0)) s();
    for (const id of [...this.entries.keys()]) this.drop(id);
    this.voices.close();
    this.apply(0);
    this.settled = { delay: 0, lowSince: null };
    this.heardMs = null;
    this.asked = false;
  }

  /** 播放畫面開啟時呼叫。接受手機麥克風；在線上房間同時加入通話。回傳關閉函式。 */
  openStage(engine?: EngineHook) {
    const r = this.link.room();
    if (engine) this.attach(engine);
    this.use.stage = true;
    if (r && isOnline(r)) this.use.call = true;
    this.start();
    return () => {
      if (!engine || this.engine === engine) this.detach();
      this.use.stage = false;
      this.stop();
    };
  }
  /** 舞台引擎就緒後掛上。 */
  attach(e: EngineHook) {
    this.detach();
    this.engine = e;
    const a = e.audio?.();
    if (a) this.unuse = this.voices.use(a.context, a.destination);
    const s = e.micStream?.();
    if (s) this.useStream(s);
    e.setPlaybackDelay?.(this.delay);
    return () => {
      if (this.engine === e) this.detach();
    };
  }
  private detach() {
    this.unuse?.();
    this.unuse = undefined;
    this.engine = null;
  }
  /** 加入線上通話。身分會變成 singer。 */
  joinCall() {
    this.use.call = true;
    const r = this.link.room(),
      m = r?.members.find((x) => x.id === this.link.me());
    if (m && !isPerformer(m)) this.link.become('singer');
    this.start();
    void this.voices.resume();
  }
  leaveCall() {
    this.use.call = false;
    if (!this.use.phoneMic) this.micOff();
    if (!this.use.stage) this.link.become('remote');
    this.stop();
  }
  /** 被請離或房間關閉：停止傳送聲音，不再加入任何房間。 */
  end() {
    this.use.call = this.use.phoneMic = false;
    void this.wake?.release().catch(() => {});
    this.wake = null;
    this.closeLine();
    this.micOff();
    this.stop();
  }
  /** 舞台還沒開也可以先開好，舞台一開就會自動接上；線上房間除外，那裡只接自己的舞台。 */
  async startPhoneMic() {
    if (!this.directOn && !this.target && isOnline(this.link.room())) return false;
    this.met = !!this.target;
    this.use.phoneMic = true;
    this.goneAt = null;
    this.start();
    const ok = await this.micOn();
    // 等待授權時已被請離或自己關掉。
    if (ok && !this.use.phoneMic) {
      if (!this.use.call) this.micOff();
      this.stop();
      return false;
    }
    if (ok) {
      void this.lockScreen();
      if (this.directOn) this.openLine();
    } else {
      this.use.phoneMic = false;
      this.stop();
    }
    return ok;
  }
  /** 舞台不見時已經沒有對象可送；過一會兒還沒回來（不是重新整理）就關掉麥克風。 */
  private guard() {
    if (this.target) this.met = true;
    const lost =
      this.met &&
      this.use.phoneMic &&
      !this.use.call &&
      !this.directOn &&
      this.mic === 'on' &&
      this.link.online() &&
      !!this.link.room() &&
      !this.target &&
      !this.peers.some((p) => p.state === 'connected');
    if (!lost) {
      this.goneAt = null;
      return;
    }
    this.goneAt ??= performance.now();
    if (performance.now() - this.goneAt >= GONE_MS) {
      this.goneAt = null;
      this.stopPhoneMic();
      this.link.stageGone?.();
    }
  }
  private openLine() {
    this.line?.close();
    this.line = null;
    const stream = this.micDev.stream;
    if (!stream || !this.link.direct) return;
    let mine: { close(): void } | null = null,
      over = false;
    const line = this.link.direct.open({
      stream,
      onstate: (s) => {
        if (over || (mine && this.line !== mine)) return;
        this.direct = s;
        if (s.phase === 'closed') {
          over = true;
          if (this.line === mine) this.line = null;
        }
      },
    });
    mine = line;
    if (!over) this.line = line;
  }
  private closeLine() {
    const l = this.line;
    this.line = null;
    l?.close();
    this.direct = null;
  }
  stopPhoneMic() {
    this.use.phoneMic = false;
    this.closeLine();
    void this.wake?.release().catch(() => {});
    this.wake = null;
    if (!this.use.call) this.micOff();
    this.stop();
  }
  private async lockScreen() {
    try {
      this.wake = (await navigator.wakeLock?.request('screen')) ?? null;
    } catch {
      /* 省電模式會拒絕 */
    }
  }
  resume() {
    return this.voices.resume().then(() => {
      this.blocked = this.voices.blocked;
    });
  }

  // ---- 麥克風 ----
  micOn(deviceId: string | null = stored<string | null>('kara_mic_id', null)): Promise<boolean> {
    const p = this.openMic(deviceId);
    this.opening = p;
    return p;
  }
  /** 最後一次開麥克風的結果；關掉後是 null。 */
  private opening: Promise<boolean> | null = null;
  private async openMic(deviceId: string | null) {
    this.mic = 'asking';
    this.micError = null;
    this.asked = false;
    try {
      if (!(await this.micDev.open({ deviceId, speakers: this.speakers })))
        return this.opening ?? false;
      this.mic = 'on';
      this.tellMic(!this.silenced);
      void this.listMics();
      return true;
    } catch (e) {
      this.mic = 'error';
      this.micError = micError(e);
      return false;
    }
  }
  micOff() {
    this.opening = null;
    this.micDev.close();
    this.mic = 'off';
    this.level = 0;
    this.tellMic(false);
  }
  /** 使用舞台引擎已開啟的麥克風。 */
  useStream(s: MediaStream) {
    this.opening = Promise.resolve(true);
    this.micDev.adopt(s);
    this.mic = 'on';
    this.micError = null;
    this.tellMic(!this.silenced);
  }
  async chooseMic(id: string) {
    store('kara_mic_id', id);
    return this.micOn(id);
  }
  async setSpeakers(on: boolean) {
    this.speakers = on;
    store('kara_voice_speakers', on);
    if (this.mic === 'on') await this.micOn(this.micId);
  }
  setMuted(on: boolean, byHost = false) {
    this.muted = on;
    this.silenced = on && (byHost || this.silenced);
    keepMuted(on ? (this.silenced ? 'host' : 'me') : null);
    if (!on) {
      this.asked = false;
      if (this.mic === 'on') this.tellMic(true);
    }
    const t = this.micDev.track;
    if (t) t.enabled = !on;
    if (on) this.level = 0;
    this.status();
  }
  /** 旁觀時選聽誰。 */
  hear(ids: string[] | null) {
    this.hearing = ids;
    this.plan();
  }
  setShifts(s: Record<string, number>) {
    this.shifts = s;
    for (const id of this.entries.keys()) this.voices.shift(id, s[id] ?? 0);
    this.plan();
  }
  setVolume(v: number) {
    this.volume = v;
    store('kara_voice_volume', v);
    this.plan();
  }
  setMaxKbps(v: number) {
    this.maxKbps = v;
    store('kara_voice_kbps', v);
  }
  get micStream() {
    return this.micDev.stream;
  }
  private async listMics() {
    this.mics = await listMics();
  }
  private tellMic(on: boolean) {
    const m = this.link.room()?.members.find((x) => x.id === this.link.me());
    if (!m || (this.told?.on ?? m.mic) === on) return;
    this.told = { on, at: performance.now() };
    this.link.send({ type: 'set_member', mic: on, order: null, latency_ms: null });
  }
  /** 伺服器說我的麥克風關了，但不是我關的：主持人把我靜音，照做。剛送出的狀態還在路上時先等一下。 */
  private heed() {
    const m = this.link.room()?.members.find((x) => x.id === this.link.me());
    if (!m || !this.link.online()) return;
    if (this.fresh) {
      this.fresh = false;
      if (this.mic === 'on') this.tellMic(!this.silenced);
    }
    if (this.told && this.told.on !== m.mic && performance.now() - this.told.at < TELL_MS) return;
    this.told = null;
    if (this.mic === 'on' && !m.mic && !this.silenced) {
      this.setMuted(true, true);
      this.link.silenced?.();
    }
  }

  // ---- 連線 ----
  private reconcile(room: Room | null, me: string | null, want: string[] | null, here: string[]) {
    if (me !== this.me) {
      for (const id of [...this.entries.keys()]) this.drop(id);
      this.me = me;
      this.told = null;
      this.fresh = true;
    }
    // 伺服器暫時斷線時，點對點連線照常運作。
    if (!want || !me || !room) return;
    this.heed();
    for (const [id, e] of this.entries)
      if (!here.includes(id)) {
        if (e.peer.state !== 'connected' || !room.members.some((m) => m.id === id)) this.drop(id);
      } else if (!want.includes(id) && !accepts(room, me, id, this.using)) this.drop(id, true);
    for (const id of want) if (!this.entries.has(id)) this.add(room, me, id);
    for (const e of this.entries.values()) {
      const m = room.members.find((x) => x.id === e.view.id);
      if (m) e.view.profile = m.profile ?? null;
      if (m?.connected) this.feed(e.view.id);
    }
  }
  private add(room: Room, me: string, id: string): Entry {
    const m = room.members.find((x) => x.id === id),
      phone = !!m && !isPerformer(m);
    this.peers.push({
      id,
      profile: m?.profile ?? null,
      source: phone ? 'phone' : 'singer',
      state: 'waiting',
      quality: 'unknown',
      rttMs: null,
      latencyMs: null,
      loss: null,
      relay: false,
      level: 0,
      muted: false,
      audible: !phone,
      late: 0,
    });
    const view = this.peers[this.peers.length - 1];
    const peer = new Peer(
      id,
      me < id,
      this.trackFor(id),
      { ice: () => this.link.ice(), cap: () => Math.min(510, Math.max(32, this.maxKbps)) * 1000 },
      {
        send: (s) => {
          if (this.link.room()?.members.find((x) => x.id === id)?.connected)
            this.link.send({ type: 'signal', to: id, data: JSON.stringify(s) });
        },
        state: (s) => {
          view.state = s;
          if (s !== 'connected') {
            view.quality = 'unknown';
            view.level = 0;
          } else {
            this.status();
            void this.tick();
          }
        },
        track: (stream, receiver) => {
          try {
            (receiver as RTCRtpReceiver & { jitterBufferTarget?: number }).jitterBufferTarget =
              phone ? 0 : 20;
          } catch {
            /* 舊版瀏覽器 */
          }
          this.voices.add(id, stream);
          this.voices.shift(id, this.shifts[id] ?? 0);
          void this.voices.resume().then(() => {
            this.blocked = this.voices.blocked;
          });
          this.phones();
          this.plan();
        },
        data: (d) => this.data(id, d),
      },
    );
    const e: Entry = {
      peer,
      view,
      theirDelay: 0,
      capture: 10,
      latency: null,
      heard: null,
      stateAt: 0,
    };
    this.entries.set(id, e);
    return e;
  }
  private drop(id: string, tell = false) {
    const e = this.entries.get(id);
    if (!e) return;
    e.peer.close(tell);
    this.entries.delete(id);
    this.voices.remove(id);
    this.peers = this.peers.filter((p) => p.id !== id);
    this.phones();
  }
  private phones() {
    this.phoneMics = this.peers
      .filter((p) => p.source === 'phone')
      .flatMap((p) => {
        const stream = this.voices.stream(p.id),
          e = this.entries.get(p.id);
        return stream && e
          ? [{ memberId: p.id, profile: p.profile, stream, latencyMs: () => e.latency ?? 0 }]
          : [];
      });
  }
  private signal(from: string, raw: string) {
    const m = parseSignal(raw),
      room = this.link.room(),
      me = this.link.me();
    if (!m || !room || !me || from === me) return;
    if (m.t === 'ask') {
      this.obey(from, room);
      return;
    }
    let e = this.entries.get(from);
    if (!e) {
      if (m.t === 'bye' || !accepts(room, me, from, this.using)) return;
      e = this.add(room, me, from);
    }
    void e.peer.receive(m as Signal);
  }
  /** 主持人請我開麥克風。只提示，由自己決定。 */
  private obey(from: string, room: Room) {
    const f = room.members.find((x) => x.id === from);
    if (from !== room.host && f?.profile?.role !== 'owner') return;
    this.asked = this.muted || this.mic !== 'on';
  }
  /** 請某人開啟麥克風。 */
  askUnmute(to: string) {
    this.link.send({
      type: 'signal',
      to,
      data: JSON.stringify({ t: 'ask', do: 'unmute' } satisfies Ask),
    });
  }
  /** 房間頁也要能回應主持人的要求，即使沒有加入通話。 */
  listen() {
    if (this.stops.length) return () => {};
    return this.link.onSignal((from, raw) => {
      if (this.stops.length) return;
      const m = parseSignal(raw),
        r = this.link.room();
      if (m?.t === 'ask' && r) this.obey(from, r);
    });
  }

  // ---- 量測與對齊 ----
  private songAt(t: number) {
    const x = this.link.room()?.transport;
    return x ? (x.playing ? x.position_ms + (t - x.at) * x.rate : x.position_ms) : 0;
  }
  private get playing() {
    const r = this.link.room();
    return !!r && r.phase === 'singing' && r.transport.playing;
  }
  private status() {
    const t = this.link.now(),
      p = this.playing ? (this.engine?.position?.() ?? null) : null;
    const m: PeerData = {
      k: 'st',
      d: Math.round(this.delay),
      c: Math.round(
        this.micDev.captureMs +
          (this.relayed ? (this.entries.get(this.relayed.id)?.latency ?? 0) : 0),
      ),
      m: this.muted || this.mic !== 'on',
      t,
      p,
    };
    for (const e of this.entries.values()) e.peer.send(m);
  }
  private data(from: string, d: PeerData) {
    const e = this.entries.get(from);
    if (!e) return;
    if (d.k === 'st') {
      e.capture = d.c;
      e.view.muted = d.m;
      let their = d.d;
      if (d.p !== null && this.playing) {
        const x = this.link.room()!.transport,
          real = (this.songAt(d.t) - d.p) / x.rate;
        if (real > -50 && real < MAX_DELAY_MS + 500) their = Math.max(0, real);
      }
      e.theirDelay =
        e.stateAt && Math.abs(their - e.theirDelay) < 60
          ? e.theirDelay + (their - e.theirDelay) * 0.3
          : their;
      e.stateAt = performance.now();
    } else if (d.k === 'lat') {
      e.heard = d.ms;
      const all = [...this.entries.values()].map((x) => x.heard).filter((x) => x !== null);
      this.heardMs = all.length ? Math.max(...all) : null;
    } else if (d.k === 'p') {
      this.lastDirect.set(`p${from}`, performance.now());
      for (const f of this.pitchFns) f(from, d.part, d.f);
    } else {
      this.lastDirect.set(`s${from}`, performance.now());
      for (const f of this.liveFns) f(from, d.score);
    }
  }
  /** 舞台引擎的麥克風可能比通話晚開（重新整理後自動恢復也是），開了就拿來傳送。還沒開就如實告訴房間，合唱才不會等一個沒有聲音的人。 */
  private syncMic() {
    if (this.relay()) return;
    if (!this.inCall || this.mic === 'on' || this.mic === 'asking') return;
    const s = this.use.stage ? this.engine?.micStream?.() : null;
    if (s?.getAudioTracks().some((t) => t.readyState === 'live')) this.useStream(s);
    else this.tellMic(false);
  }
  /** 在線上房間用自己的手機當麥克風：手機只連到自己的舞台，由舞台轉給其他人。回傳是否正在轉送。 */
  private relay() {
    const r = this.link.room(),
      phone = this.use.stage && this.inCall && isOnline(r) ? this.phoneMics[0] : undefined,
      was = this.relayed;
    if (phone && phone.stream !== was?.stream) {
      // 用複本傳送，在這裡靜音才不會連評分也停掉。
      const copy = new MediaStream(phone.stream.getAudioTracks().map((x) => x.clone()));
      this.relayed = {
        stream: phone.stream,
        id: phone.memberId,
        copy,
        own: was ? was.own : this.mic === 'on',
      };
      this.useStream(copy);
      this.unrelay(was);
    } else if (!phone && was) {
      this.relayed = null;
      this.unrelay(was);
      if (was.own && this.use.call) void this.micOn();
      else this.micOff();
    }
    return !!phone;
  }
  private unrelay(x: Rtc['relayed']) {
    for (const t of x?.copy.getTracks() ?? []) t.stop();
  }
  private relayed: {
    stream: MediaStream;
    id: string;
    copy: MediaStream;
    /** 之前自己的麥克風是不是開著 */ own: boolean;
  } | null = null;
  private async tick() {
    this.syncMic();
    this.heed();
    this.guard();
    await Promise.all(
      [...this.entries].map(async ([id, e]) => {
        const s = await e.peer.poll();
        if (!this.entries.has(id)) return;
        const v = e.view;
        if (!s) return;
        const ms = oneWayMs({
          rttMs: s.rttMs,
          jitterBufferMs: s.jitterBufferMs,
          captureMs: e.capture,
          outputMs: v.source === 'phone' ? 0 : this.voices.outputMs,
        });
        e.latency =
          ms === null
            ? e.latency
            : e.latency === null || Math.abs(ms - e.latency) > 80
              ? ms
              : e.latency + (ms - e.latency) * 0.35;
        v.rttMs = s.rttMs;
        v.loss = s.loss;
        v.relay = s.relay;
        v.quality = quality(s);
        v.latencyMs = e.latency;
        if (e.latency !== null) e.peer.send({ k: 'lat', ms: Math.round(e.latency) });
      }),
    );
    this.plan();
    this.status();
    this.report();
    this.blocked = this.voices.blocked;
  }
  private plan() {
    const room = this.link.room(),
      me = this.link.me();
    if (!room || !me) return;
    const singers = singersOf(room),
      playing = this.playing && singers.length > 0,
      list = [...this.entries.values()].filter(
        (e) => e.view.source === 'singer' && e.view.state === 'connected',
      );
    const p = planFor(
        singingMode(room),
        me,
        singers,
        list.map((e) => ({
          id: e.view.id,
          delay: e.theirDelay,
          latency: e.latency === null ? null : e.latency + this.voices.extraMs(e.view.id),
        })),
        playing,
      ),
      heard = (id: string) => !isTogether(room) || !this.hearing || this.hearing.includes(id);
    this.settled = settle(this.settled, p.delay, performance.now(), playing);
    if (this.settled.delay !== this.delay) this.apply(this.settled.delay);
    // 一人一句遇到齊唱時，晚到的歌聲會干擾，所以壓低。
    const duck =
        singingMode(room) === 'split' && playing && this.part === 'all' && singers.includes(me)
          ? 0.35
          : 1,
      extra = Math.max(0, this.settled.delay - p.delay);
    for (const v of p.voices) {
      const e = this.entries.get(v.id);
      if (!e) continue;
      e.view.audible = v.audible && heard(v.id);
      e.view.late = Math.max(0, v.late - extra);
      this.voices.set(
        v.id,
        playing && p.delay > 0 && v.audible ? v.pad + extra : 0,
        v.audible && heard(v.id) ? this.volume * duck : 0,
      );
    }
    for (const e of this.entries.values())
      if (e.view.source === 'phone') this.voices.set(e.view.id, 0, 0);
  }
  private apply(ms: number) {
    this.delay = ms;
    this.engine?.setPlaybackDelay?.(ms);
  }
  /** 目前這句的分部，由舞台在換句時告知。只影響一人一句的齊唱段落。 */
  setActivePart(p: Part | null) {
    if (p === this.part) return;
    this.part = p;
    this.plan();
  }
  /** 回報給伺服器。合唱模式回報「上一位到我」，其他情況回報「我到對方」。每次回報都會廣播整個房間，所以限制頻率。 */
  private report() {
    const room = this.link.room(),
      me = this.link.me();
    if (!room || !me || !this.entries.size) return;
    const order = singersOf(room),
      i = order.indexOf(me),
      ms =
        singingMode(room) === 'chain' && i > 0
          ? (this.entries.get(order[i - 1])?.latency ?? null)
          : this.heardMs,
      now = performance.now();
    if (ms === null || now - this.reported.at < REPORT_MS || Math.abs(ms - this.reported.ms) < 15)
      return;
    this.reported = { at: now, ms };
    this.link.send({ type: 'set_member', mic: null, order: null, latency_ms: Math.round(ms) });
  }
  private meters() {
    const l = this.mic === 'on' ? this.micDev.level : 0;
    if (Math.abs(l - this.level) > 0.02) this.level = l;
    for (const e of this.entries.values()) {
      const x = e.view.muted ? 0 : this.voices.level(e.view.id);
      if (Math.abs(x - e.view.level) > 0.02) e.view.level = x;
    }
  }

  // ---- 遠端歌手的音高與分數 ----
  /** 優先走點對點（較快、帶身分）；有人沒連上時同時經伺服器送。 */
  private spread(direct: string, viaServer: ClientMessage) {
    // 一起唱時，正在唱的人看不到別人的音高，不必為他們送。
    const room = this.link.room(),
      me = this.link.me(),
      skip = room && isTogether(room) && viaServer.type === 'pitch' ? singersOf(room) : [];
    let missing = !room;
    for (const m of room?.members ?? [])
      if (
        m.id !== me &&
        !skip.includes(m.id) &&
        m.connected &&
        m.kind !== 'remote' &&
        !this.entries.get(m.id)?.peer.canSend
      )
        missing = true;
    for (const e of this.entries.values()) e.peer.send(direct);
    if (missing) this.link.send(viaServer);
  }
  sendPitch(part: Part, frames: PitchFrame[]) {
    if (frames.length) this.spread(packPitch(part, frames), { type: 'pitch', part, frames });
  }
  sendLive(score: LiveScore) {
    this.spread(JSON.stringify({ k: 's', score }), { type: 'live', score });
  }
  /** `from` 是成員 id；主機內建音訊送出的為 null。 */
  onPitch(fn: (from: string | null, part: Part, frames: PitchFrame[]) => void) {
    this.pitchFns.add(fn);
    return () => {
      this.pitchFns.delete(fn);
    };
  }
  onLive(fn: (from: string | null, score: LiveScore) => void) {
    this.liveFns.add(fn);
    return () => {
      this.liveFns.delete(fn);
    };
  }
  /** 收到伺服器轉送的版本。兩秒內已直接從同一人收到就略過。 */
  fromServer(
    m:
      | { type: 'pitch'; member_id?: string | null; part: Part; frames: PitchFrame[] }
      | { type: 'live'; member_id?: string | null; score: LiveScore },
  ) {
    const from = m.member_id ?? null;
    if (
      from &&
      performance.now() -
        (this.lastDirect.get(`${m.type === 'pitch' ? 'p' : 's'}${from}`) ?? -FAR_MS) <
        FAR_MS
    )
      return;
    if (m.type === 'pitch') for (const f of this.pitchFns) f(from, m.part, m.frames);
    else for (const f of this.liveFns) f(from, m.score);
  }
}
