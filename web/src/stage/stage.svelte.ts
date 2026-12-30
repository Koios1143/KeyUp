import { reactionOf } from '@/lib/rtc/reactions';
import { Reactions } from './reactions.svelte';
import { reactionLevel } from '@/pages/remote/permissions';
import { untrack } from 'svelte';
import {
  api,
  ApiFail,
  upkeep,
  type Badge,
  type Chart,
  type F0Track,
  type Judge,
  type LiveScore,
  type MonitorMode,
  type Part,
  type Performance,
  type PitchFrame,
  type Profile,
  type QueueItem,
  type Room,
  type ScoreResult,
  type SingerSlot,
  type Transport,
  type VoiceFx,
} from '@/lib/api';
import { t } from '@/lib/i18n';
import { rtc, stageKind } from '@/lib/rtc';
import { heardKey, shiftTo } from './watch';
import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';
import { socket } from '@/lib/state/socket';
import { toast } from '@/lib/state/toast.svelte';
import { nowAndNext, onTurn, teamScore, turnsOf } from '@/lib/relay';
import { applyPlan } from '@/lib/take/plan';
import { fullFx } from '@/lib/ui/voice-fx/fx';
import { Track } from './chart/hits';
import { prepare, type PLine, type Prepared } from './chart/prepare';
import { BrowserEngine } from './engine/browser';
import { isSeek, type Wire, wirePosition } from './engine/clock';
import {
  DEFAULT_MICS,
  defaultMic,
  loadMics,
  savedMics,
  saveMics,
  serverMics,
  type MicOptions,
} from './engine/mics';
import { NativeEngine } from './engine/native';
import { recordable, type Voiced } from './engine/take';
import { recorded } from '@/lib/recorded';
import type { EngineState, Singer, StageEngine } from './engine/types';
import { assignParts, giveMics, shareMic, type Cast, type MicSlot } from './parts';
import { party } from '@/pages/remote/party.svelte';
import { sharesMic, swapMics } from '@/app/queue/queue';

export type Role = 'host' | 'mirror' | 'singer' | 'native';
export type Notice = {
  id: number;
  kind: 'queue' | 'guard' | 'tune';
  text: string;
  who: Profile | null;
};
export type Take = { score: LiveScore['last_line'] | null; trail: { t: number; m: number }[] };
const EMPTY: EngineState = {
  status: 'empty',
  loaded: 0,
  buffering: false,
  locked: false,
  scoring: false,
  mics: [],
};
export const newId = () =>
  crypto.randomUUID?.() ??
  ([1e7].join('') + -1e3 + -4e3 + -8e3 + -1e11).replace(/[018]/g, (c) =>
    (+c ^ (crypto.getRandomValues(new Uint8Array(1))[0] & (15 >> (+c / 4)))).toString(16),
  );
const PHONE = 8,
  same = (a: Chart | null, b: Chart | null) =>
    JSON.stringify([a?.lines, a?.notes]) === JSON.stringify([b?.lines, b?.notes]);

/**
 * The hub of the stage: hands the room state to the engine, and the engine's results to the UI and
 * the server.
 * The server decides the flow (preparing, starting, next song), and the engine decides where the
 * audio is.
 */
export class Stage {
  engine = $state.raw<StageEngine | null>(null);
  role = $state<Role>('mirror');
  st = $state.raw<EngineState>(EMPTY);
  prep = $state.raw<Prepared | null>(null);
  singers = $state.raw<Singer[]>([]);
  tracks = $state.raw<Track[]>([]);
  live = $state<Partial<Record<Part, LiveScore>>>({});
  results = $state.raw<Performance[] | null>(null);
  badges = $state.raw<{ profile: string; badge: Badge }[]>([]);
  levels = $state<Record<number, { db: number; midi: number | null }>>({});
  problem = $state<'audio' | null>(null);
  /**
   * Whether this song is scored. Simple mode songs, and songs requested with scoring off, have only
   * music, video and lyrics.
   */
  scored = $state(true);
  /** The host allows microphones. A change during a song applies from the next one. */
  micAllowed = $state(session.microphone);
  simple = $state(false);
  offset = $state(0);
  noChart = $state(false);
  /** Relay: each person sings only their assigned lines */
  relay = $state(false);
  pos = $state(0);
  notices = $state.raw<Notice[]>([]);
  readonly reactions = new Reactions();
  micOpts = $state.raw<MicOptions>(structuredClone(DEFAULT_MICS));
  asked = $state(false);
  autoplay = $state(true);
  resultMs = $state(12000);
  videoOffset = $state(0);
  /** A microphone capturing room sound; it is never played. */
  roomMic = $state(false);
  /**
   * How many milliseconds the picture appears after the sound; lyrics, pitch and video are advanced
   * by this much.
   */
  screenDelay = $state(0);
  nativeMonitor = $state<MonitorMode | undefined>(undefined);
  readyAt = $state(0);
  held = $state(false);
  resultAt = $state(0);
  /**
   * Practice: the indexes of the looped lines, whether it is now the demo or your turn, and the
   * result of the previous pass.
   */
  practice = $state.raw<{
    line: number;
    guided: boolean;
    listen: boolean;
    take: Take | null;
    rounds: number;
  } | null>(null);
  /** The judgement of each line, used by the UI to show text. */
  onjudge: ((part: Part, judge: Judge) => void) | null = null;
  private off: (() => void)[] = [];
  private item: QueueItem | null = null;
  /** Whether to score is decided when the song starts. Kept on retry or engine change. */
  private judged: {
    id: string;
    on: boolean;
  } | null = null;
  private chart: Chart | null = null;
  private f0: F0Track | null = null;
  private run = 0;
  private done = false;
  private difficulty: 'easy' | 'normal' | 'hard' = 'normal';
  private seen: Wire | null = null;
  private told: Wire | null = null;
  private outbox = new Map<Part, PitchFrame[]>();
  private timers: ReturnType<typeof setInterval>[] = [];
  private rtcOff: (() => void) | null = null;
  private phones = new Map<string, { index: number; off: (() => void) | null }>();
  private micSlots: MicSlot[] = [];
  private n = 0;
  private lines = new Map<Part, string>();
  private wake: WakeLockSentinel | null = null;
  private kind = socket.hello.kind;
  private tookSlots = '';
  /** The offset of the chart the engine holds */
  private sent = 0;
  /** The current chart as it was before the offset was applied */
  private raw: Chart | null = null;
  /** The chart the engine holds */
  private given: { raw: Chart | null; chart: Chart | null } = {
    raw: null,
    chart: null,
  };
  /** How far the song had been sung when the connection dropped */
  private lostAt: number | null = null;
  private saveLater?: ReturnType<typeof setTimeout>;
  private startAt = 0;
  /** The singers being recorded for this song */
  private agreed = new Set<string>();
  /** The relay assignment of the current chart */
  private plan = '';
  private fxAt = -1e4;
  private pullLater?: ReturnType<typeof setTimeout>;

  /**
   * With `mics: false` no microphone is opened and only externally supplied pitch is used (demo
   * mode).
   */
  constructor(private readonly opts: { mics: boolean } = { mics: true }) {
    const kind = stageKind();
    if (socket.hello.kind !== kind) {
      if (room.online && import.meta.env.MODE !== 'mock') socket.reconnect({ kind });
      else socket.hello.kind = kind;
    }
    void this.settings();
    this.off.push(
      socket.on('result', (m) => {
        this.results = m.performances;
      }),
      socket.on('song_updated', (m) => void this.refresh(m.song.id)),
      socket.on('badge_earned', (m) => {
        if (!this.badges.some((x) => x.profile === m.profile.id && x.badge.id === m.badge.id))
          this.badges = [...this.badges, { profile: m.profile.id, badge: m.badge }];
      }),
      socket.on('reaction', (m) => {
        const id = reactionOf(m.emoji);
        if (id)
          this.reactions.add(
            id,
            m.member_id,
            room.room?.members.find((x) => x.id === m.member_id)?.profile ?? null,
            reactionLevel(room.room) === 'full',
          );
      }),
      () => this.reactions.clear(),
      rtc.onPitch((from, part, frames) => {
        if (this.role === 'singer') this.engine?.pushPitch(this.partOf(from, part), frames);
      }),
      rtc.onLive((from, score) => {
        if (this.role === 'singer')
          this.engine?.pushLive({ ...score, part: this.partOf(from, score.part) });
      }),
      $effect.root(() => this.effects()),
    );
    this.timers.push(
      setInterval(() => this.report(), 1000),
      setInterval(() => this.flush(), 90),
    );
    const vis = () => {
      if (!document.hidden) void this.awake();
    };
    document.addEventListener('visibilitychange', vis);
    this.off.push(() => document.removeEventListener('visibilitychange', vis));
  }
  private async settings() {
    // The monitoring method the host actually uses (wiring taken into account), readable by
    // everyone; null without the native engine.
    void upkeep.audioStatus().then(
      (a) => {
        this.nativeMonitor = a?.monitor ?? this.nativeMonitor;
      },
      () => {},
    );
    try {
      const s = await api.settings();
      this.autoplay = s.party?.autoplay ?? true;
      this.resultMs = s.party?.show_result_ms ?? 12000;
      this.difficulty = s.difficulty ?? 'normal';
      const a = s.audio;
      if (a) {
        this.videoOffset = a.video_offset_ms || 0;
        this.screenDelay = a.screen_delay_ms || 0;
        if (this.engine instanceof BrowserEngine) {
          this.engine.setMaster(a.master ?? 1);
          void this.engine.setOutput(a.output_device);
        }
        if (!savedMics())
          this.micOpts = {
            ...this.micOpts,
            roundTripMs: a.round_trip_ms ?? null,
            cancelBleed: a.cancel_bleed ?? true,
            monitor: a.monitor,
          };
        this.roomMic = a.mic_wiring === 'room';
        if (this.roomMic && this.micOpts.monitor !== 'off')
          this.micOpts = { ...this.micOpts, monitor: 'off' };
        // The settings may arrive after the microphone. While the microphone is not open, pass only
        // the latency, without triggering the permission prompt.
        const e = this.engine;
        if (e instanceof BrowserEngine)
          void e.setMics(e.micOptions.mics.length ? this.micOpts : { ...this.micOpts, mics: [] });
      }
    } catch {
      /* Only the owner can read it; others use the default. */
    }
  }
  /**
   * Everyone shares one capture, so it cannot tell who is singing: it is counted once and everyone
   * gets the same score.
   */
  /** Swaps the two microphones for this song; applies only to this browser's own microphones. */
  swappedFor = $state<string | null>(null);
  /**
   * Swap when two people picked up each other's microphone; null means not needed or not possible.
   */
  readonly swap = $derived.by(() => {
    const i = room.current;
    if (!i || this.shared || room.room?.mode !== 'local' || i.singers.length !== 2) return null;
    const l = swapMics($state.snapshot(i.singers) as SingerSlot[], room.room.mics);
    if (l)
      return () =>
        room.send({
          type: 'update_item',
          item_id: i.id,
          key: null,
          rate: null,
          scoring: null,
          singers: l,
        });
    const [a, b] = this.singers,
      own = (s?: Singer) =>
        s?.source === 'local' &&
        s.mic !== undefined &&
        this.micSlots.some((m) => m.index === s.mic);
    return this.role === 'host' && own(a) && own(b) && a.mic !== b.mic
      ? () => {
          this.swappedFor = this.swappedFor === i.id ? null : i.id;
        }
      : null;
  });
  /**
   * Whether singers can be changed on this screen. In an online room each person sings for
   * themselves, so they are not changed here.
   */
  /** Whose voice is being recorded for this song. */
  taping = $derived(
    recorded(room.room, room.current, {
      host: session.info?.features.recording !== false,
      native: this.role === 'native',
    }),
  );
  get recastable() {
    const i = room.current;
    return !!i && this.role !== 'mirror' && this.role !== 'singer' && room.room?.mode === 'local';
  }
  get shared() {
    const r = room.room;
    return (
      r?.mode === 'local' &&
      (!!r.shared_mic ||
        sharesMic(r.current?.singers ?? []) ||
        (this.sharedFor !== null && this.sharedFor === r.current?.id))
    );
  }
  /**
   * When the host has no microphones configured and only this browser's microphone is used, decide
   * here whether this song shares it; the value is the queue item id.
   */
  sharedFor = $state<string | null>(null);
  /**
   * Cannot tell who is singing, so everyone gets the same score. In a relay the lines tell them
   * apart.
   */
  get joined() {
    return this.shared && !this.relay && this.singers.length > 1;
  }
  /** The people handed to the engine for scoring. */
  private get voices() {
    return this.joined ? this.singers.slice(0, 1) : this.singers;
  }
  /** An online room where everyone sings the same song at the same time. */
  readonly together = $derived(room.room?.mode === 'together');
  /** I am not singing this song, only watching and listening. */
  readonly watching = $derived(
    this.together &&
      !!room.current &&
      !room.current.singers.some((s) => s.member_id === room.memberId),
  );
  /**
   * The backing track key while watching: follows the key sung by the people being heard; when they
   * differ, the one used by most.
   */
  readonly watchKey = $derived(this.watching ? heardKey(room.room!, rtc.hearing) : null);
  /** Which key the backing track this singer hears is in. */
  private keyOf(part: Part) {
    const id = this.singers.find((s) => s.part === part)?.memberId;
    return this.together && id && id !== room.memberId
      ? (room.room?.members.find((m) => m.id === id)?.key ?? 0)
      : (room.transport?.key ?? 0);
  }
  /**
   * The key you last used when singing together. The room does not remember it after a song change.
   */
  private sungKey = 0;
  readonly turns = $derived(this.relay && this.prep ? turnsOf(this.prep.chart) : []);
  /** In a relay, whose turn it is, who is next and how many seconds are left. */
  readonly turn = $derived.by(() => {
    const x = nowAndNext(this.turns, this.pos),
      of = (p: Part) =>
        p === 'all' ? this.singers : this.singers.filter((s) => s.scorePart === p);
    return (
      x && {
        now: of(x.now.part),
        part: x.now.part,
        next: x.next && of(x.next.part),
        nextPart: x.next?.part ?? null,
        left: Math.max(0, x.left / 1000 / this.rate),
      }
    );
  });
  /** Team total score, weighted by how long each person sings. */
  readonly team = $derived(
    this.relay && this.prep
      ? teamScore(
          this.live,
          this.prep.chart.notes,
          this.singers.map((s) => s.scorePart),
          this.pos,
        )
      : null,
  );
  private partOf(from: string | null, part: Part): Part {
    return (from && this.singers.find((s) => s.memberId === from)?.part) || part;
  }

  // ---- Reactive wiring ----
  private effects() {
    // Without permission to be the main screen, switch to watching.
    // Left the local room earlier: opening the stage means coming back to use it.
    $effect(() => {
      if (room.refused === 'left') untrack(() => room.comeBack());
    });
    $effect(() => {
      if (room.refused === 'forbidden' && socket.hello.kind === 'stage')
        untrack(() => socket.reconnect({ kind: 'viewer' }));
    });
    const role = $derived.by<Role | null>(() => {
      const r = room.room;
      if (!r) return null;
      if (session.info?.native_audio && r.mode === 'local') return 'native';
      if (r.mode !== 'local')
        return r.members.find((m) => m.id === room.memberId)?.kind === 'viewer'
          ? 'mirror'
          : 'singer';
      return r.host === room.memberId ? 'host' : 'mirror';
    });
    $effect(() => {
      const x = role;
      if (x) untrack(() => this.setup(x));
    });
    const id = $derived(room.current?.id ?? null),
      songKey = $derived(`${room.current?.song.id}:${room.current?.song.readiness.playable}`);
    const scoring = $derived(`${room.current?.scoring}:${session.info?.features.scoring}`);
    $effect(() => {
      void id;
      void songKey;
      void scoring;
      const e = this.engine;
      untrack(() => {
        if (e) void this.open(room.current);
      });
    });
    const phase = $derived(room.room?.phase ?? 'idle');
    $effect(() => {
      const p = phase;
      untrack(() => this.enter(p));
    });
    $effect(() => {
      void [room.transport?.position_ms, this.problem, phase];
      untrack(() => this.giveUp());
    });
    $effect(() => {
      const tr = room.transport,
        p = phase,
        e = this.engine,
        up = this.st.status;
      void up;
      void this.watchKey;
      if (tr && e) {
        void [
          tr.playing,
          tr.position_ms,
          tr.at,
          tr.rate,
          tr.key,
          tr.mix.lead,
          tr.mix.instrumental,
          tr.mix.backing,
          tr.mix.mic,
          tr.loop_ms,
          tr.fill_in,
          tr.guide_voice,
        ];
        untrack(() => this.follow(tr, p === 'singing'));
      }
    });
    $effect(() => {
      const up = room.online;
      untrack(() => {
        if (!up) this.cut();
      });
    });
    // The host turned microphones off or on: apply only when not singing. Turning recording off
    // stops it immediately, and what was already recorded is not uploaded.
    const mics = $derived(session.microphone),
      keeps = $derived(session.info?.features.recording !== false);
    $effect(() => {
      void mics;
      void phase;
      untrack(() => this.allowMics());
    });
    const kept = $derived(
      JSON.stringify([
        keeps,
        room.current?.id,
        room.current?.record,
        room.current?.unrecorded,
        room.current?.singers.map((s) => s.profile?.id),
      ]),
    );
    $effect(() => {
      void kept;
      untrack(() => this.consent());
    });
    // Singers or microphones changed.
    const cast = $derived(
      JSON.stringify([
        room.current?.singers.map((s) => [s.part, s.profile?.id, s.mic_id, s.member_id]),
        room.room?.mode,
        this.shared,
        this.swappedFor,
        room.room?.mode === 'local'
          ? null
          : room.room?.members.map((m) => [m.id, m.mic, m.connected, m.order]),
        room.current?.relay?.plan,
      ]),
    );
    $effect(() => {
      void cast;
      void this.st.mics;
      untrack(() => this.recast());
    });
    $effect(() => {
      const list = rtc.phoneMics;
      untrack(() => this.syncPhones(list));
    });
    const micKey = $derived(
      JSON.stringify(room.room?.mics?.map((m) => [m.id, m.gain_db, m.fx]) ?? []),
    );
    $effect(() => {
      void micKey;
      if (this.role === 'host' && this.engine) untrack(() => this.pullMics());
    });
    // Singing together: while watching, do not open the microphone, and shift others' singing to
    // the key I hear; the waiting room must tell everyone how much has loaded here.
    const watch = $derived(this.watching);
    let was = watch;
    $effect(() => {
      const w = watch;
      untrack(() => {
        if (w === was) return;
        was = w;
        if (!w) rtc.hear(null);
        if (this.engine instanceof BrowserEngine) void this.initMics(this.engine);
      });
    });
    const shifts = $derived(
      JSON.stringify(this.watchKey === null ? {} : shiftTo(room.room!, this.watchKey)),
    );
    $effect(() => {
      const s = shifts;
      untrack(() => rtc.setShifts(JSON.parse(s)));
    });
    $effect(() => {
      void this.st.loaded;
      void this.st.status;
      void room.self?.loaded;
      void phase;
      untrack(() => this.tellLoaded());
    });
    // Howling prevention: hand the room setting to the engine, and notify once each time it is
    // detected.
    const guard = $derived(room.room?.feedback?.setting ?? null),
      howl = $derived(!!room.room?.feedback?.active.length || this.st.mics.some((m) => m.feedback));
    $effect(() => {
      const e = this.engine;
      if (e instanceof BrowserEngine) e.setGuard(guard);
    });
    $effect(() => {
      if (howl) untrack(() => this.notice('guard', t('stage.howl'), null));
    });
    // Song request notifications.
    let known: Set<string> | null = null;
    $effect(() => {
      const q = room.queue.map((x) => ({
        id: x.id,
        title: x.song.title,
        who: x.requested_by ?? null,
      }));
      untrack(() => {
        if (known)
          for (const x of q)
            if (!known.has(x.id) && phase !== 'idle') this.notice('queue', x.title, x.who);
        known = new Set([...q.map((x) => x.id), ...(room.current ? [room.current.id] : [])]);
      });
    });
  }
  private setup(role: Role) {
    const kind = role === 'host' || role === 'singer' ? 'browser' : 'native';
    this.role = role;
    if (this.engine?.kind === kind) {
      this.applyRole();
      return;
    }
    this.teardown();
    let e: StageEngine;
    try {
      e =
        kind === 'browser'
          ? new BrowserEngine()
          : new NativeEngine({
              room: () => room.room,
              now: () => socket.now(),
              on: (type, fn) => socket.on(type, fn as never),
            });
    } catch (err) {
      console.error('[stage]', err);
      this.problem = 'audio';
      return;
    }
    this.engine = e;
    this.st = e.state;
    this.item = null;
    e.on('state', (s) => {
      const was = this.st.status;
      this.st = s;
      if (s.status === 'failed' && was !== 'failed' && this.item) this.fail();
    });
    e.on('level', (l) => {
      this.levels[l.mic] = { db: l.db, midi: l.midi };
    });
    e.on('pitch', ({ part, frames, local }) => {
      const own = this.tracks.find((x) => x.part === part),
        turns = this.turns;
      own?.push(
        turns.length
          ? frames.map((f) =>
              f.midi === null || onTurn(turns, own.scorePart, f.t_ms) ? f : { ...f, midi: null },
            )
          : frames,
        this.keyOf(part),
      );
      if (local && this.scored)
        this.outbox.set(part, [...(this.outbox.get(part) ?? []), ...frames]);
    });
    e.on('live', ({ score, local }) => {
      if (!this.scored) return;
      this.live[score.part] = score;
      this.tracks.find((x) => x.part === score.part)?.mark(score.techniques);
      const l = score.last_line;
      if (l && this.lines.get(score.part) !== l.line_id) {
        this.lines.set(score.part, l.line_id);
        if (local || !this.together) this.onjudge?.(score.part, l.judge);
        this.takeLine(score);
      }
      if (local) {
        rtc.sendLive(score);
        if (this.role === 'host') room.send({ type: 'live', score });
      }
    });
    e.on('jump', (j) => {
      if (j.reason === 'loop' || j.reason === 'seek') {
        for (const x of this.tracks) x.clearFrom(j.to);
        this.lines.clear();
        if (j.reason === 'loop') this.round();
      }
      this.report();
    });
    e.on('ended', () => void this.end());
    if (e instanceof BrowserEngine) {
      void this.initMics(e);
      void this.settings();
    }
    this.applyRole();
  }
  private applyRole() {
    const e = this.engine;
    this.rtcOff?.();
    this.rtcOff = null;
    if (e instanceof BrowserEngine) {
      e.follow(this.role === 'singer' ? () => room.position() : null);
      this.rtcOff = rtc.openStage(e);
    }
  }
  /**
   * An audio file failed to read midway or the audio engine stopped: the screen offers retry and
   * skip, and the room stays where it is.
   */
  private fail() {
    this.problem = 'audio';
    if (this.role !== 'host' || room.room?.phase !== 'singing' || !this.engine || this.done) return;
    this.startAt = Math.max(0, this.engine.position() || this.startAt);
    this.tell(false, this.startAt);
  }
  private teardown() {
    this.rtcOff?.();
    this.rtcOff = null;
    for (const p of this.phones.values()) p.off?.();
    this.phones.clear();
    this.engine?.dispose();
    this.engine = null;
    this.st = EMPTY;
  }

  // ---- Songs ----
  /** The current song changed: hand over the previous song's score first, then load the new one. */
  private async open(item: QueueItem | null, resume = 0) {
    const e = this.engine;
    if (!e || (item && item.id === this.item?.id && this.st.status !== 'failed')) {
      if (item) {
        this.item = item;
        this.rescore(item);
      }
      return;
    }
    const run = ++this.run;
    if (this.item && !this.done) await this.submit(this.item, true);
    if (run !== this.run) return;
    // Fade out first when skipping.
    if (e.playing && e.hush) {
      await e.hush(200);
      if (run !== this.run) return;
    }
    this.item = item;
    this.done = false;
    this.prep = null;
    this.chart = null;
    this.f0 = null;
    this.live = {};
    this.lines.clear();
    this.problem = null;
    this.noChart = false;
    this.practice = null;
    this.tracks = [];
    this.singers = [];
    this.seen = this.told = null;
    this.raw = null;
    this.lostAt = null;
    this.pos = 0;
    this.agreed = new Set();
    this.plan = '';
    this.relay = false;
    this.loadFrom = null;
    e.unload();
    this.simple = item?.song.mode === 'simple';
    if (!item || this.judged?.id !== item.id || room.room?.phase !== 'singing') {
      this.judged = item && { id: item.id, on: this.scores(item) };
      this.allowMics(true);
    }
    this.scored = this.judged?.on ?? false;
    if (!item) return;
    if (!item.song.readiness.playable) {
      this.problem = 'audio';
      return;
    }
    // When joining midway, start from the room's current position. Record it first, because this is
    // the position reported while loading.
    const now = room.transport,
      at = now && room.room?.phase === 'singing' ? Math.max(0, wirePosition(now, socket.now())) : 0;
    this.startAt = resume || (at > 1500 ? at : 0);
    const [chart, f0] = await Promise.all([
      api.chart(item.song.id).catch(() => null),
      api.f0(item.song.id).catch(() => null),
    ]);
    if (run !== this.run) return;
    this.chart = chart?.lines ? chart : null;
    this.f0 = f0 && !Array.isArray(f0) ? f0 : null;
    this.noChart = !this.chart?.lines.length;
    this.offset = this.sent = this.chart?.offset_ms ?? 0;
    this.recast(true);
    const tr = room.transport;
    if (tr) e.setTune(this.tune(tr, room.room?.phase === 'singing'));
    this.given = { raw: this.raw, chart: this.shownChart() };
    try {
      const up = e.load(
        { song: item.song, chart: this.shownChart(), f0: this.f0 },
        {
          singers: this.voices,
          difficulty: this.difficulty,
          startMs: this.startAt,
          scoring: this.scored,
          shared: this.shared,
        },
      );
      this.record();
      /* On load the engine first clears the previous song's recording settings. */
      await up;
      this.consent();
    } catch (err) {
      if (run === this.run) {
        console.error('[stage] load', err);
        this.problem = 'audio';
      }
    }
  }
  /**
   * Nudge lyric timing (positive is later). Takes effect immediately; someone with permission saves
   * it to the song later.
   */
  nudge(d: number) {
    if (!this.chart || !this.prep) return;
    const v = Math.max(-10000, Math.min(10000, Math.round((this.offset + d) / 10) * 10));
    this.shift(v);
    clearTimeout(this.saveLater);
    const chart = this.chart,
      id = this.item!.song.id;
    if (session.me && !session.isGuest)
      this.saveLater = setTimeout(
        () =>
          void api
            .putChart(id, $state.snapshot(chart) as Chart)
            .catch(() => toast(t('stage.offset_unsaved'), 'bad')),
        900,
      );
  }
  private shift(v: number) {
    this.chart = { ...this.chart!, offset_ms: v };
    this.offset = v;
    this.prep = null;
    this.tracks = [];
    this.recast(true);
    this.engine?.setOffset(v - this.sent);
  }
  /**
   * Lyrics or notes were updated during the song (for example background processing finished or
   * someone saved). When only the offset changes, scoring is not interrupted.
   */
  private async refresh(id: string) {
    const item = this.item;
    if (!item || item.song.id !== id || !this.engine || (!this.chart && !this.noChart)) return;
    const c = await api.chart(id).catch(() => null);
    if (this.item !== item || !c?.lines || (c.offset_ms === this.offset && same(c, this.chart)))
      return;
    if (this.chart && same(c, this.chart)) {
      this.shift(c.offset_ms);
      return;
    }
    this.chart = c;
    this.noChart = !c.lines.length;
    this.offset = c.offset_ms;
    this.prep = null;
    this.tracks = [];
    this.recast(true);
    this.sing();
  }
  /**
   * Hand the current singers and chart to the engine and restart scoring. `keep`: on a change of
   * person or microphone, those unchanged keep their score uninterrupted.
   */
  private sing(keep = false) {
    const chart = this.shownChart(),
      opts = { scoring: this.scored, shared: this.shared };
    // A chart that differs only by a timing nudge counts as the same: the engine keeps the original
    // and adds the offset.
    if (keep && same(this.raw, this.given.raw)) {
      this.engine?.setSingers(this.voices, this.given.chart, { ...opts, keep: true });
      return;
    }
    this.sent = this.offset;
    this.given = { raw: this.raw, chart };
    this.engine?.setSingers(this.voices, chart, opts);
  }
  /** Whether this song is to be scored. */
  private scores(item: QueueItem | null) {
    return (
      item?.song.mode !== 'simple' &&
      item?.scoring !== false &&
      session.info?.features.scoring !== false
    );
  }
  /** Scoring was toggled before the start. A change made midway counts from the next song. */
  private rescore(item: QueueItem) {
    const on = this.scores(item);
    if (on === this.scored || room.room?.phase !== 'ready') return;
    this.scored = on;
    this.judged = { id: item.id, on };
    this.tracks = [];
    this.recast(true);
    this.sing();
  }
  retry() {
    const x = this.item,
      at = this.startAt;
    if (this.engine?.broken) {
      this.teardown();
      this.setup(this.role);
    }
    this.item = null;
    this.done = true;
    void this.open(x, at);
  }
  private shownChart(): Chart | null {
    return this.prep?.chart ?? null;
  }
  /** Decide again who sings what with which microphone. */
  private recast(force = false) {
    const r = room.room,
      item = room.current;
    if (!r || !item || item.id !== this.item?.id || (!this.chart && !force)) return;
    // The chart and the relay assignment are combined here; when the line counts do not match,
    // treat it as no relay.
    const plan = item.relay?.plan ?? '',
      chart = this.chart && applyPlan(this.chart, plan),
      relay = !!chart && chart !== this.chart,
      cast: Cast[] = assignParts(item, r, relay),
      on = (i: number) => this.st.mics[i]?.status === 'on',
      phones = [...this.phones]
        .filter(([, p]) => p.off)
        .map(([memberId, p]) => ({
          index: p.index,
          id: null,
          profileId: r.members.find((m) => m.id === memberId)?.profile?.id ?? null,
          memberId,
        }));
    const next =
      this.role === 'host' || this.role === 'singer'
        ? this.shared
          ? shareMic(cast, { mics: this.micSlots.filter((m) => on(m.index)), phones }, relay)
          : giveMics(cast, {
              online: this.role === 'singer',
              me: room.memberId,
              mics: this.micSlots.filter((m) => on(m.index)),
              phones,
            })
        : cast.map(({ micId: _, ...s }) => ({ ...s, source: 'remote' as const }));
    const [x, y] = next;
    if (
      this.swappedFor === item.id &&
      next.length === 2 &&
      x.source === 'local' &&
      y.source === 'local'
    )
      [x.mic, y.mic] = [y.mic, x.mic];
    const key = this.slotsKey(next) + plan;
    if (!force && key === this.tookSlots) return;
    this.tookSlots = key;
    let old = this.tracks;
    if (!this.prep || plan !== this.plan) {
      this.prep = chart ? prepare(chart) : null;
      this.raw = chart;
      this.plan = plan;
      old = [];
    }
    this.relay = relay;
    this.singers = next;
    this.tracks =
      this.prep && this.scored
        ? this.shownVoices().map(
            (s) =>
              old.find((x) => x.part === s.part && x.scorePart === s.scorePart) ??
              new Track(s.part, s.scorePart, this.prep!),
          )
        : [];
    if (!force) this.sing(true);
    this.record();
  }
  /**
   * Whose pitch lines to draw. When singing together, only your own; only watchers see everyone's.
   */
  private shownVoices() {
    return this.together && !this.watching
      ? this.voices.filter((s) => s.memberId === room.memberId)
      : this.voices;
  }
  private slotsKey(l: Singer[]) {
    return JSON.stringify([
      this.shared,
      ...l.map((s) => [s.part, s.scorePart, s.source, s.mic, s.profile?.id, s.memberId]),
    ]);
  }
  private enter(p: Room['phase']) {
    if (p === 'ready' || p === 'singing') this.badges = [];
    if (p === 'ready') {
      this.readyAt = performance.now();
      this.held = false;
      this.results = null;
    }
    if (p === 'result') {
      this.resultAt = performance.now();
      this.practice = null;
    }
    if (p === 'singing' && this.done && this.item) {
      // Sing the same song again from the result screen.
      this.done = false;
      this.results = null;
      this.live = {};
      this.lines.clear();
      this.tracks = this.tracks.map((x) => new Track(x.part, x.scorePart, this.prep!));
      this.sing();
      this.engine?.seek(Math.max(0, room.position()));
    }
    void this.awake();
    if (p === 'singing' && (this.role === 'host' || this.role === 'singer')) this.report();
  }
  /**
   * This song cannot be played: when ending early there is no score to wait for, so report right
   * away.
   */
  private giveUp() {
    const tr = room.transport;
    if (
      this.problem &&
      this.role === 'host' &&
      this.item &&
      room.room?.phase === 'singing' &&
      tr &&
      tr.position_ms >= this.item.song.duration_ms
    )
      room.send({ type: 'finished', result: [] });
  }
  private async end() {
    if (this.done || !this.item) return;
    if (room.transport?.loop_ms) return;
    await this.submit(this.item, false);
  }
  private async submit(item: QueueItem, partial: boolean) {
    this.done = true;
    const e = this.engine;
    if (!e || (this.role !== 'host' && this.role !== 'singer')) return;
    // Watchers have no score to hand in.
    if (this.together && !item.singers.some((s) => s.member_id === room.memberId)) return;
    const got: { singer: Singer; score: ScoreResult | null }[] = this.scored
        ? (await e.finish()).filter((x) => x.score.coverage > 0)
        : [],
      list = partial ? got.filter((x) => x.score!.coverage >= 0.5) : got;
    // Unscored songs send an empty result, and the server goes straight to the next song.
    if (partial && !list.length) return;
    const all = this.joined
      ? list.flatMap(({ score }) => this.singers.map((singer) => ({ singer, score })))
      : list;
    const takes = this.agreed.size ? ((await e.voices?.()) ?? []) : [];
    if (!this.scored)
      for (const singer of this.singers)
        if (takes.some((x) => x.people.includes(singer.profile?.id ?? '')))
          // A record is needed even without a score, so the recording has somewhere to go.
          all.push({ singer, score: null });
    const result = all.map(({ singer, score }): Performance => ({
      id: newId(),
      song_id: item.song.id,
      song_title: item.song.title,
      song_artist: item.song.artist,
      profile_id: singer.profile?.id ?? null,
      part: singer.part,
      key: this.together ? this.sungKey : item.key,
      rate: item.rate,
      score,
      recording: null,
      room_id: null,
      partners: [],
      personal_best: false,
      sung_at: Date.now(),
    }));
    room.send({ type: 'finished', result });
    void this.upload(result, takes);
  }

  // ---- Recordings ----
  /**
   * This song's recording switch and who opted out, with the same rules as the server. People not
   * signed in have no score to attach a recording to, so they are not recorded.
   */
  private consent() {
    const i = room.current;
    // Already on the next song; the previous score may not have been submitted yet.
    if (!this.item || i?.id !== this.item.id) return;
    const on =
        i.record &&
        session.info?.features.recording !== false &&
        (this.role === 'host' || this.role === 'singer'),
      next = new Set(
        on
          ? i.singers.flatMap((s) =>
              s.profile && !i.unrecorded?.includes(s.profile.id) ? [s.profile.id] : [],
            )
          : [],
      );
    if (next.size === this.agreed.size && [...next].every((x) => this.agreed.has(x))) return;
    this.agreed = next;
    this.record();
  }
  private record() {
    const here = this.singers.flatMap((s) =>
      s.profile && this.agreed.has(s.profile.id) ? [s.profile.id] : [],
    );
    this.engine?.setRecorded?.(this.agreed.size ? recordable(this.singers, this.agreed) : [], here);
  }
  /**
   * Each recording is uploaded once; people sharing a microphone use the same one. The server
   * accepts it only after the score is written, so ask first and then send: when rejected midway
   * through an upload, the browser often cannot see why.
   */
  private async upload(list: Performance[], takes: Voiced[]) {
    const jobs = new Map<Voiced, string[]>();
    for (const p of list) {
      const best = takes
        .filter((x) => p.profile_id && x.people.includes(p.profile_id))
        .sort((a, b) => b.heard - a.heard)[0];
      if (best) jobs.set(best, [...(jobs.get(best) ?? []), p.id]);
    }
    for (const [take, [id, ...others]] of jobs)
      for (let n = 0; ; n++) {
        try {
          for (const x of [id, ...others]) await api.performance(x);
          const saved = await api.putRecording(id, take.wav, others, {
            rate: take.rate,
            keys: take.keys,
            fx: take.mic < PHONE ? this.fxOf(take.mic) : null,
          });
          // The recording has not finished uploading when the result screen receives this; it can
          // be played once the upload completes.
          this.results =
            this.results?.map((x) =>
              x.id === id || others.includes(x.id)
                ? { ...x, recording: x.recording ?? saved.recording }
                : x,
            ) ?? null;
          break;
        } catch (e) {
          const code = e instanceof ApiFail ? e.code : '';
          if (code === 'forbidden' || code === 'feature_disabled') break;
          if (n < 6 && (code === 'not_found' || code === 'offline')) {
            await new Promise((r) => setTimeout(r, 400 * 2 ** n));
            continue;
          }
          console.error('[stage] recording', e);
          toast(t('stage.record_unsaved'), 'bad');
          break;
        }
      }
  }

  // ---- Playback state ----
  get rate() {
    return room.transport?.rate ?? 1;
  }
  get transportKey() {
    return room.transport?.key ?? 0;
  }
  private tune(tr: Transport, singing: boolean) {
    return {
      playing: singing && tr.playing,
      rate: tr.rate,
      key: this.watchKey ?? tr.key,
      mix: $state.snapshot(tr.mix),
      loop: tr.loop_ms ? ([tr.loop_ms[0], tr.loop_ms[1]] as [number, number]) : null,
      fillIn: tr.fill_in,
      voice: tr.guide_voice ?? null,
    };
  }
  /**
   * Connection lost. The song keeps playing here; record the position, so that on reconnecting "the
   * old position where it stopped" can be told apart from "someone jumped".
   */
  private cut() {
    if (this.role === 'host' && this.engine?.playing && !this.done)
      this.lostAt ??= this.engine.position();
  }
  /**
   * Whether the first position received after reconnecting is the old one where the server stopped.
   * If so, this side is authoritative and does not jump back.
   */
  private ahead(w: Wire): boolean {
    const from = this.lostAt;
    this.lostAt = null;
    return (
      from !== null &&
      w.playing &&
      w.position_ms >= from - 1500 &&
      w.position_ms <= this.engine!.position() + 450
    );
  }
  private follow(tr: Transport, singing: boolean) {
    const e = this.engine!;
    if (e.kind === 'native') return;
    const w: Wire = {
        playing: tr.playing && singing,
        position_ms: tr.position_ms,
        at: tr.at,
        rate: tr.rate,
      },
      now = socket.now();
    if (singing) this.sungKey = tr.key;
    e.setTune(this.tune(tr, singing));
    if (this.lostAt !== null && room.online && this.ahead(w)) {
      this.seen = w;
      this.report();
      return;
    }
    if (
      singing &&
      this.st.status === 'ready' &&
      !(this.role === 'singer' && w.playing && e.playing)
    )
      if (isSeek(w, now, e.position(), this.role === 'singer' ? [] : [this.seen, this.told])) {
        e.seek(wirePosition(w, now));
        this.told = null;
      }
    this.seen = w;
  }
  private loadFrom: { at: number; loaded: number } | null = null;
  private loadSaid: { item: string; n: number; at: number } | null = null;
  private loadAgain?: ReturnType<typeof setTimeout>;
  /**
   * Waiting room: report every ten percent loaded. Count as ready once the rest is sure to arrive
   * in time, without waiting for the whole song to download.
   */
  private tellLoaded() {
    const i = this.item,
      r = room.room,
      me = room.self;
    if (
      !r ||
      !me ||
      !i ||
      !this.together ||
      r.phase !== 'ready' ||
      r.current?.id !== i.id ||
      me.kind === 'remote' ||
      me.kind === 'viewer'
    )
      return;
    const s = this.st,
      now = performance.now();
    if (s.status !== 'ready' && s.status !== 'loading') return;
    this.loadFrom ??= { at: now, loaded: s.loaded };
    const spent = now - this.loadFrom.at,
      got = s.loaded - this.loadFrom.loaded,
      rest = got > 0 ? (spent * (1 - s.loaded)) / got : Infinity,
      sure = s.loaded >= 1 || (spent > 3000 && rest * 2 < i.song.duration_ms);
    const n = s.status === 'ready' && sure ? 100 : Math.min(90, Math.floor(s.loaded * 10) * 10);
    if ((me.loaded ?? -1) >= n) return;
    clearTimeout(this.loadAgain);
    this.loadAgain = setTimeout(() => this.tellLoaded(), 2000);
    if (this.loadSaid?.item === i.id && this.loadSaid.n >= n && now - this.loadSaid.at < 1900)
      return;
    this.loadSaid = { item: i.id, n, at: now };
    room.send({ type: 'set_member', mic: null, order: null, latency_ms: null, loaded: n });
  }
  private report() {
    const e = this.engine,
      tr = room.transport;
    if (
      this.role !== 'host' ||
      !e ||
      room.room?.phase !== 'singing' ||
      !tr?.playing ||
      this.done ||
      !this.item ||
      this.st.status === 'failed'
    )
      return;
    const ready = this.st.status === 'ready',
      playing = ready && e.playing && !this.st.buffering,
      position_ms = ready ? Math.max(0, e.position()) : this.startAt;
    this.tell(playing, position_ms);
  }
  /**
   * Leaving the stage deliberately: fade out first, then tell the room it is paused here. Reloading
   * the page does not count as leaving; playback resumes on its own.
   */
  async rest(ms: number) {
    const e = this.engine;
    if (e?.playing) await e.hush?.(ms);
    if (
      (this.role === 'host' || this.role === 'native') &&
      this.adjust &&
      room.transport?.playing &&
      room.room?.phase === 'singing'
    )
      room.send({ type: 'pause' });
  }
  private tell(playing: boolean, position_ms: number) {
    this.told = { playing, position_ms, at: socket.now(), rate: this.rate };
    room.send({ type: 'position', position_ms, playing });
  }
  private flush() {
    for (const [part, frames] of this.outbox)
      if (frames.length) rtc.sendPitch(part, frames.splice(0, 100));
  }
  /**
   * Call once per frame; returns the position the speakers are at right now. The gap before singing
   * starts is negative.
   */
  tick(): number {
    const p =
      (this.engine?.position() ?? 0) + (this.engine?.playing ? this.screenDelay * this.rate : 0);
    const shown = Math.max(0, p);
    if (Math.abs(shown - this.pos) > 160) this.pos = shown;
    return p;
  }
  /** "Sing again" on the idle screen: the last song finished or skipped within an hour. */
  get lastSung(): QueueItem | null {
    const h = room.room?.history?.[0];
    return h && socket.now() - h.finished_at < 3_600_000 ? h.item : null;
  }
  /** Start over with the same singers and key. */
  again(x: QueueItem) {
    void this.unlock();
    room.send({
      type: 'enqueue',
      song_id: x.song.id,
      key: x.key,
      next: true,
      singers: $state.snapshot(x.singers) as QueueItem['singers'],
      relay: $state.snapshot(x.relay) ?? null,
    });
    room.send({ type: 'play' });
  }
  /**
   * Whether play, pause, key change, speed, mix and restoring the original vocals are allowed.
   * Guests of an online room can adjust only songs they requested or are singing.
   */
  get adjust() {
    return party.can.adjust;
  }
  /**
   * Key change, mix, restoring the original vocals. When singing together they affect only
   * yourself, so everyone can adjust them; watchers hear the singer's key.
   */
  get tunable() {
    return party.can.tune;
  }
  /** The limit on playing depends on the phase: the result screen counts the same as skipping. */
  get play() {
    return party.can.play;
  }
  /**
   * Skip, restart, jump between sections, loop. A member's stage on their own device follows the
   * party rules too.
   */
  get disrupt() {
    return party.can.disrupt;
  }
  seek(ms: number) {
    if (this.disrupt) room.send({ type: 'seek', position_ms: Math.max(0, ms) });
  }
  /** Get the browser to allow sound, without touching the microphone. */
  async allowSound() {
    this.asked = true;
    await this.engine?.unlock();
    void rtc.resume();
  }
  async unlock() {
    this.asked = true;
    const ok = (await this.engine?.unlock()) ?? true;
    if (
      this.engine instanceof BrowserEngine &&
      this.micAllowed &&
      this.micOpts.mics.length &&
      !this.st.mics.some((m) => m.status === 'on')
    )
      await this.engine.setMics(this.micOpts);
    void rtc.resume();
    return ok;
  }

  // ---- Microphone ----
  /**
   * The host's microphone switch. `fresh`: just switched to a new song; otherwise leave it alone
   * while singing and while the previous score has not been handed in.
   */
  private allowMics(fresh = false) {
    const on = session.microphone;
    if (
      on === this.micAllowed ||
      (!fresh &&
        (room.room?.phase === 'singing' || (this.item && this.item.id !== room.current?.id)))
    )
      return;
    this.micAllowed = on;
    if (this.engine instanceof BrowserEngine) void this.initMics(this.engine);
  }
  /**
   * It notifies when the user changes to "allow" in the browser; it must be kept to receive that.
   */
  private micRight: PermissionStatus | null | undefined;
  private async initMics(e: BrowserEngine) {
    if (!this.opts.mics || !this.micAllowed || this.watching) {
      this.micOpts = { ...this.micOpts, mics: [] };
      if (this.st.mics.length) await e.setMics(this.micOpts);
      return;
    }
    this.setMicSource();
    const mine = session.me?.singer.fx;
    if (mine && !this.micSlots[0]?.id && this.micOpts.mics[0])
      this.micOpts = {
        ...this.micOpts,
        mics: this.micOpts.mics.map((m, i) => (i ? m : { ...m, fx: fullFx(mine) })),
      };
    const p = await navigator.permissions
      ?.query({ name: 'microphone' as PermissionName })
      .catch(() => null);
    this.micRight = p;
    if (p)
      p.onchange = () => {
        if (
          p.state === 'granted' &&
          this.engine === e &&
          this.st.mics.some((m) => m.status === 'denied')
        )
          void e.setMics(this.micOpts);
      };
    if ((p?.state === 'granted' || rtc.allowed) && this.engine === e)
      // Some browsers answer "prompt" every time, but a microphone that was open in the call or on
      // the previous stage means it is allowed.
      await e.setMics(this.micOpts);
  }
  /**
   * It is your turn in an online room but the microphone is not open. The button must be visible
   * after the song starts too, otherwise the whole song gets no score.
   */
  get mute() {
    return (
      this.role === 'singer' &&
      this.scored &&
      this.singers.some((s) => s.source === 'none' && s.memberId === room.memberId) &&
      !this.st.mics.some((m) => m.status === 'starting')
    );
  }
  get micDenied() {
    return this.st.mics.some((m) => m.status === 'denied');
  }
  /**
   * This device's own saved settings come first, then the microphones in the system settings, and
   * finally the default microphone.
   */
  private setMicSource() {
    const own = savedMics(),
      list = (room.room?.mics ?? []).filter((m) => m.enabled).slice(0, 4);
    if (own || !list.length || this.role === 'singer') {
      this.micOpts = own ? loadMics() : { ...this.micOpts, mics: [defaultMic()] };
      this.micSlots = this.micOpts.mics.map((_, index) => ({
        index,
        id: list[index]?.id ?? null,
        profileId: list[index]?.profile_id ?? null,
      }));
      return;
    }
    this.micOpts = { ...this.micOpts, mics: serverMics(list) };
    this.micSlots = list.map((m, index) => ({ index, id: m.id, profileId: m.profile_id ?? null }));
  }
  /**
   * This microphone's settings on the server, also visible to the phone remote; without one it
   * belongs only to this device.
   */
  serverMic(i: number) {
    const id = this.role === 'host' ? this.micSlots[i]?.id : null;
    return id ? (room.room?.mics.find((m) => m.id === id) ?? null) : null;
  }
  /**
   * Effects currently applied: server settings, the signed-in user's own preferences, this device's
   * settings.
   */
  fxOf(i: number): VoiceFx {
    const s = this.serverMic(i);
    return fullFx(s?.fx ?? this.micOpts.mics[i]?.fx);
  }
  setFx(i: number, fx: VoiceFx) {
    this.fxAt = performance.now();
    if (this.engine instanceof BrowserEngine) this.engine.setMicFx(i, fx);
    this.micOpts = {
      ...this.micOpts,
      mics: this.micOpts.mics.map((m, k) => (k === i ? { ...m, fx } : m)),
    };
    saveMics(this.micOpts);
    const s = this.serverMic(i);
    if (s) room.send({ type: 'set_mic_fx', mic_id: s.id, fx });
  }
  /**
   * Follow when a phone or another device changes a microphone, or when the server applies a
   * singer's own effects. Not written back to local settings.
   */
  private pullMics() {
    const e = this.engine;
    if (!(e instanceof BrowserEngine)) return;
    clearTimeout(this.pullLater);
    const wait = 600 - (performance.now() - this.fxAt);
    if (wait > 0) {
      this.pullLater = setTimeout(() => this.pullMics(), wait);
      return;
    } // Do not get pulled back by stale values from the server while dragging.
    let gain = false;
    const mics = this.micOpts.mics.map((m, i) => {
      const s = this.serverMic(i);
      if (!s) return m;
      const fx = fullFx(s.fx);
      if (JSON.stringify(fx) !== JSON.stringify(m.fx)) e.setMicFx(i, fx);
      gain ||= s.gain_db !== m.gainDb;
      return { ...m, fx, gainDb: s.gain_db };
    });
    this.micOpts = { ...this.micOpts, mics };
    if (gain) void e.setMics(this.micOpts);
  }
  async setMics(o: MicOptions) {
    this.micOpts.mics.forEach((m, i) => {
      const s = this.serverMic(i),
        x = o.mics[i];
      if (s && o.mics.length === this.micOpts.mics.length && x && x.gainDb !== s.gain_db)
        room.send({ type: 'set_mic_gain', mic_id: s.id, gain_db: x.gainDb });
    });
    this.micOpts = o;
    this.micSlots = o.mics.map((_, index) => ({
      index,
      id: this.micSlots[index]?.id ?? null,
      profileId: this.micSlots[index]?.profileId ?? null,
    }));
    saveMics(o);
    if (this.engine instanceof BrowserEngine) await this.engine.setMics(o);
  }
  private syncPhones(list: typeof rtc.phoneMics) {
    const e = this.engine;
    if (!(e instanceof BrowserEngine)) return;
    for (const [id, p] of this.phones)
      if (!list.some((x) => x.memberId === id)) {
        p.off?.();
        this.phones.delete(id);
      }
    for (const x of list)
      if (!this.phones.has(x.memberId)) {
        let index = PHONE;
        while ([...this.phones.values()].some((p) => p.index === index)) index++;
        const p: { index: number; off: (() => void) | null } = { index, off: null };
        this.phones.set(x.memberId, p);
        void e.addMicStream(index, x.stream, x.latencyMs).then((off) => {
          if (this.phones.get(x.memberId) === p) {
            p.off = off;
            this.recast();
          } else off();
        });
      }
    this.recast();
  }

  // ---- Practice ----
  /**
   * Practice one line: looped, optionally slowed down, with the demo on odd passes and your own
   * singing on even ones.
   */
  practise(line: PLine | number, fromResult = false) {
    const l = typeof line === 'number' ? this.prep?.lines[line] : line;
    if (!l || !this.disrupt) return;
    const a = Math.max(0, l.start_ms - 1200),
      b = Math.max(a + 1500, l.end_ms + 500);
    if (fromResult) room.send({ type: 'restart' });
    room.send({ type: 'set_loop', loop_ms: [a, b] });
    this.seek(a);
    if (!fromResult && !room.transport?.playing) room.send({ type: 'play' });
    const guided = this.practice?.guided ?? true;
    this.practice = { line: l.index, guided, listen: guided, take: null, rounds: 0 };
    this.guide();
  }
  setGuided(on: boolean) {
    if (!this.practice) return;
    this.practice = { ...this.practice, guided: on, listen: on };
    this.guide();
  }
  stopPractice() {
    if (!this.practice) return;
    this.practice = null;
    this.engine?.setGuide(null);
    room.send({ type: 'set_loop', loop_ms: null });
  }
  private guide() {
    const p = this.practice,
      lead = p ? (p.listen ? 0.9 : 0) : null;
    if (this.engine?.kind === 'native') {
      if (lead !== null && room.transport)
        room.send({ type: 'set_mix', mix: { ...$state.snapshot(room.transport.mix), lead } });
    } else this.engine?.setGuide(lead);
  }
  private round() {
    const p = this.practice;
    if (!p) return;
    this.practice = { ...p, rounds: p.rounds + 1, listen: p.guided ? !p.listen : false };
    this.guide();
  }
  private takeLine(score: LiveScore) {
    const p = this.practice,
      l = p && this.prep?.lines[p.line];
    if (!p || !l || p.listen || score.last_line?.line_id !== l.id) return;
    const tr = this.tracks.find((x) => x.part === score.part);
    this.practice = {
      ...p,
      take: {
        score: score.last_line,
        trail: tr?.trail.filter((x) => x.t >= l.start_ms - 200 && x.t <= l.end_ms + 200) ?? [],
      },
    };
  }

  // ---- Miscellaneous ----
  notice(kind: Notice['kind'], text: string, who: Profile | null = null) {
    const id = ++this.n;
    this.notices = [
      ...this.notices.filter((x) => kind !== 'tune' || x.kind !== 'tune').slice(-2),
      { id, kind, text, who },
    ];
    setTimeout(() => {
      this.notices = this.notices.filter((x) => x.id !== id);
    }, { guard: 6000, queue: 4200, tune: 2000 }[kind]);
  }
  private async awake() {
    const p = room.room?.phase;
    if (p === 'idle' || !p) {
      void this.wake?.release().catch(() => {});
      this.wake = null;
    } else if (!this.wake || this.wake.released) {
      try {
        this.wake = (await navigator.wakeLock?.request('screen')) ?? null;
      } catch {
        /* Power saving mode or insecure connection. */
      }
    }
  }
  name(s: Singer) {
    return (
      s.profile?.name ??
      room.room?.members.find((m) => m.id === s.memberId)?.profile?.name ??
      t('stage.singer_n', { n: 'abcdefgh'.indexOf(s.part) + 1 })
    );
  }
  dispose() {
    this.run++;
    clearTimeout(this.loadAgain);
    rtc.hear(null);
    if (this.micRight) this.micRight.onchange = null;
    clearTimeout(this.pullLater);
    for (const f of this.off) f();
    for (const i of this.timers) clearInterval(i);
    this.teardown();
    void this.wake?.release().catch(() => {});
    if (
      import.meta.env.MODE !== 'mock' &&
      ['stage', 'viewer', 'singer'].includes(socket.hello.kind)
    )
      socket.reconnect({ kind: this.kind === 'stage' ? 'remote' : this.kind });
  }
}
