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

/**
 * Interface for the connection to the room. Production connects the socket; tests can replace it.
 */
export interface Link {
  room(): Room | null;
  me(): string | null;
  online(): boolean;
  /** ICE servers to use for this room */
  ice(): RTCIceServer[];
  /** Server time in milliseconds. */
  now(): number;
  send(m: ClientMessage): void;
  onSignal(fn: (from: string, data: string) => void): () => void;
  /** Rejoin the same room as a different kind of client. */
  become(kind: ClientKind): void;
  /** The room host has just muted this user. */
  silenced?(): void;
  /** The stage is gone and the phone microphone has been turned off. */
  stageGone?(): void;
  /**
   * When the host plays with its built-in audio, the phone microphone sends straight to the host
   * instead of over a connection between browsers.
   */
  direct?: {
    on(): boolean;
    open(o: { stream: MediaStream; onstate: (s: DirectState) => void }): { close(): void };
  };
}
/**
 * A phone microphone sending straight to the host. `latencyMs` is from the phone microphone to the
 * host mix, excluding the speakers.
 */
export type DirectState = {
  phase: 'connecting' | 'live' | 'reconnecting' | 'closed';
  error: string | null;
  latencyMs: number | null;
  weak: boolean;
  muted: boolean;
};
/** Hooks provided by the stage engine. All optional. */
export interface EngineHook {
  /**
   * How many real milliseconds the backing track and picture should lag the room clock. The engine
   * smooths the transition itself.
   */
  setPlaybackDelay?(ms: number): void;
  /** Song position being heard right now (output latency subtracted). Used to timestamp voice. */
  position?(): number;
  /** Lets other people's voices go through the same output. */
  audio?(): { context: AudioContext; destination: AudioNode } | null;
  /** A microphone the engine opened itself. When provided, it is not opened a second time. */
  micStream?(): MediaStream | null;
}
export type MicState = 'off' | 'asking' | 'on' | 'error';
export type PeerView = {
  id: string;
  profile: Profile | null;
  /** phone is a phone microphone, used only for scoring and recording and not played by default */
  source: 'singer' | 'phone';
  state: PeerState;
  quality: Quality;
  rttMs: number | null;
  /** From the other person singing to this user hearing it */
  latencyMs: number | null;
  loss: number | null;
  relay: boolean;
  level: number;
  muted: boolean;
  audible: boolean;
  /** How much later the voice is than this user's backing track */
  late: number;
};
export type PhoneMic = {
  memberId: string;
  profile: Profile | null;
  stream: MediaStream;
  /** Time by which pitch is shifted earlier when scoring */
  latencyMs: () => number;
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
    /* Private browsing */
  }
};

/**
 * The mute state follows the tab: it does not unmute itself after a reload. `host` means the room
 * host muted it.
 */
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
      /* Private browsing */
    }
  };

/**
 * Call, phone microphone and voice alignment. One for the whole site, uninterrupted by page
 * changes.
 */
export class Rtc {
  peers = $state<PeerView[]>([]);
  mic = $state<MicState>('off');
  micError = $state<MicError | null>(null);
  muted = $state(wasMuted() !== null);
  /** The room host muted this user; cleared once the user unmutes */
  silenced = $state(wasMuted() === 'host');
  level = $state(0);
  /** A microphone was opened since the page loaded, so the browser allows it. */
  allowed = false;
  micLabel = $state('');
  micId = $state<string | null>(null);
  mics = $state.raw<{ id: string; label: string }[]>([]);
  /** How late the backing track currently needs to be. */
  delay = $state(0);
  /** Time from this user singing to others receiving it, as measured by them (the maximum). */
  heardMs = $state<number | null>(null);
  /**
   * The room host asked this user to turn on the microphone. Only a prompt; it is not turned on
   * automatically.
   */
  asked = $state(false);
  /** The browser is blocking sound; the user needs to click once. */
  blocked = $state(false);
  phoneMics = $state.raw<PhoneMic[]>([]);
  volume = $state(stored('kara_voice_volume', 1));
  speakers = $state(stored('kara_voice_speakers', false));
  maxKbps = $state(stored('kara_voice_kbps', 128));
  use = $state({ call: false, phoneMic: false, stage: false });
  /** While watching, listen only to these people; null is everyone. */
  hearing = $state.raw<string[] | null>(null);
  /**
   * While watching, how many semitones each singer must be shifted to match the key of the backing
   * track heard here.
   */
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
  /**
   * State while the phone microphone sends straight to the host; null means this route is not in
   * use
   */
  direct = $state.raw<DirectState | null>(null);
  /** Whether this room's phone microphones should send straight to the host */
  get directOn() {
    return !!this.link.direct?.on();
  }
  /** The destination of the phone microphone; null means no stage is open. */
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
  /** Microphone state just sent, waiting for the server's response */
  private told: {
    on: boolean;
    at: number;
  } | null = null;
  private stops: (() => void)[] = [];
  private reported = { at: 0, ms: -1 };
  private pitchFns = new Set<(from: string | null, part: Part, f: PitchFrame[]) => void>();
  private liveFns = new Set<(from: string | null, s: LiveScore) => void>();
  private lastDirect = new Map<string, number>();
  private wake: WakeLockSentinel | null = null;
  private line: { close(): void } | null = null;
  private goneAt: number | null = null;
  /** A stage has been connected since this time the microphone was opened */
  private met = false;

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
  // ---- On and off ----
  /**
   * When sending straight to the host, do not set up browser-to-browser connections for phone
   * microphones.
   */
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

  /**
   * Called when a playback screen opens. Accepts phone microphones; in online rooms also joins the
   * call. Returns a close function.
   */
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
  /** Attach once the stage engine is ready. */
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
  /** Join the online call. The client kind becomes singer. */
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
  /** Removed or the room closed: stop sending audio and join no more rooms. */
  end() {
    this.use.call = this.use.phoneMic = false;
    void this.wake?.release().catch(() => {});
    this.wake = null;
    this.closeLine();
    this.micOff();
    this.stop();
  }
  /**
   * Can be started before a stage is open and connects automatically when one opens; except in
   * online rooms, which connect only to your own stage.
   */
  async startPhoneMic() {
    if (!this.directOn && !this.target && isOnline(this.link.room())) return false;
    this.met = !!this.target;
    this.use.phoneMic = true;
    this.goneAt = null;
    this.start();
    const ok = await this.micOn();
    // Removed, or turned it off yourself, while waiting for permission.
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
  /**
   * With the stage gone there is nobody to send to; if it does not come back after a while (not a
   * reload), turn off the microphone.
   */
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
      /* Refused in power saving mode */
    }
  }
  resume() {
    return this.voices.resume().then(() => {
      this.blocked = this.voices.blocked;
    });
  }

  // ---- Microphone ----
  micOn(deviceId: string | null = stored<string | null>('kara_mic_id', null)): Promise<boolean> {
    const p = this.openMic(deviceId);
    this.opening = p;
    return p;
  }
  /**
   * The microphone stream that came from elsewhere. It ends with the stage that opened it.
   * `own`: whether this device's own microphone was on before.
   */
  private lent: { stream: MediaStream; own: boolean } | null = null;
  private get borrowing() {
    return this.mic === 'on' && !!this.lent && this.micDev.stream === this.lent.stream;
  }
  /** Result of the last microphone opening; null after it is turned off. */
  private opening: Promise<boolean> | null = null;
  private async openMic(deviceId: string | null) {
    this.mic = 'asking';
    this.micError = null;
    this.asked = false;
    try {
      if (!(await this.micDev.open({ deviceId, speakers: this.speakers })))
        return this.opening ?? false;
      this.mic = 'on';
      this.allowed = true;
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
  /** Use a microphone the stage engine has already opened. */
  private useStream(s: MediaStream) {
    this.lent = {
      stream: s,
      own: this.borrowing ? this.lent!.own : this.mic === 'on',
    };
    this.opening = Promise.resolve(true);
    this.micDev.adopt(s);
    this.mic = 'on';
    this.allowed = true;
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
  /** Choose whom to hear while watching. */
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
  /**
   * The server says this microphone is off but it was not turned off here: the room host muted it,
   * so comply. Wait a moment first while a just-sent state is still on its way.
   */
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

  // ---- Connections ----
  private reconcile(room: Room | null, me: string | null, want: string[] | null, here: string[]) {
    if (me !== this.me) {
      for (const id of [...this.entries.keys()]) this.drop(id);
      this.me = me;
      this.told = null;
      this.fresh = true;
    }
    // When the server is briefly disconnected, peer-to-peer connections keep working.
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
            /* Older browsers */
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
  /** The room host asks this user to turn on the microphone. Only a prompt; the user decides. */
  private obey(from: string, room: Room) {
    const f = room.members.find((x) => x.id === from);
    if (from !== room.host && f?.profile?.role !== 'owner') return;
    this.asked = this.muted || this.mic !== 'on';
  }
  /** Ask someone to turn on their microphone. */
  askUnmute(to: string) {
    this.link.send({
      type: 'signal',
      to,
      data: JSON.stringify({ t: 'ask', do: 'unmute' } satisfies Ask),
    });
  }
  /** The room page must also respond to the room host's requests, even without joining the call. */
  listen() {
    if (this.stops.length) return () => {};
    return this.link.onSignal((from, raw) => {
      if (this.stops.length) return;
      const m = parseSignal(raw),
        r = this.link.room();
      if (m?.t === 'ask' && r) this.obey(from, r);
    });
  }

  // ---- Measurement and alignment ----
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
  /**
   * The stage engine's microphone may open after the call does (also on automatic restore after a
   * reload); once open, send it. While not yet open, tell the room truthfully, so singing together
   * does not wait for someone with no audio. Closing the stage, or changing its microphone, leaves
   * the old stream silent, so the current one has to replace it.
   */
  private syncMic() {
    if (this.relay()) return;
    const old = this.borrowing ? this.lent : null;
    if (this.mic === 'asking' || (!old && (this.mic === 'on' || !this.inCall))) return;
    const s = this.use.stage ? this.engine?.micStream?.() : null;
    if (s?.getAudioTracks().some((t) => t.readyState === 'live')) {
      if (s !== old?.stream) this.useStream(s);
    } else if (!old) this.tellMic(false);
    else if (old.own && this.use.call) void this.micOn();
    else this.micOff();
  }
  /**
   * Using your own phone as the microphone in an online room: the phone connects only to your own
   * stage, which relays it to the others. Returns whether it is relaying.
   */
  private relay() {
    const r = this.link.room(),
      phone = this.use.stage && this.inCall && isOnline(r) ? this.phoneMics[0] : undefined,
      was = this.relayed;
    if (phone && phone.stream !== was?.stream) {
      // Send a copy, so that muting here does not stop scoring too.
      const copy = new MediaStream(phone.stream.getAudioTracks().map((x) => x.clone()));
      this.relayed = {
        stream: phone.stream,
        id: phone.memberId,
        copy,
        own: was ? was.own : this.borrowing ? this.lent!.own : this.mic === 'on',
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
    /** Whether this device's own microphone was on before */
    own: boolean;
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
    // When split by line reaches a unison part, the late voices are distracting, so they are turned
    // down.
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
  /**
   * The part of the current line, reported by the stage on each line change. Only affects unison
   * sections when split by line.
   */
  setActivePart(p: Part | null) {
    if (p === this.part) return;
    this.part = p;
    this.plan();
  }
  /**
   * Report to the server. In Chain mode report "previous singer to this client", otherwise "this
   * client to the other side". Every report is broadcast to the whole room, so the frequency is
   * limited.
   */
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

  // ---- Pitch and score of remote singers ----
  /**
   * Prefer peer-to-peer (faster and carries identity); when someone is not connected, also send
   * through the server.
   */
  private spread(direct: string, viaServer: ClientMessage) {
    // When singing together, those singing do not see others' pitch, so there is no need to send it
    // for them.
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
  /** `from` is the member id; null when sent by the host's built-in audio. */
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
  /**
   * A version relayed by the server. Skipped if it was received directly from the same person
   * within two seconds.
   */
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
