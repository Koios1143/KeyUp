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
 * 舞台的中樞：把房間狀態交給引擎，把引擎的結果交給畫面與伺服器。
 * 伺服器決定流程（準備、開始、下一首），引擎決定聲音播到哪裡。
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
  /** 這首歌是否評分。簡易模式的歌，或點歌時選擇不評分的，只有音樂、影片與歌詞。 */
  scored = $state(true);
  /** 主機允許使用麥克風。演唱中改變時，下一首才套用。 */ micAllowed = $state(session.microphone);
  simple = $state(false);
  offset = $state(0);
  noChart = $state(false);
  /** 接力：每個人只唱分配給自己的句子 */ relay = $state(false);
  pos = $state(0);
  notices = $state.raw<Notice[]>([]);
  readonly reactions = new Reactions();
  micOpts = $state.raw<MicOptions>(structuredClone(DEFAULT_MICS));
  asked = $state(false);
  autoplay = $state(true);
  resultMs = $state(12000);
  videoOffset = $state(0);
  /** 收現場聲音的麥克風，永遠不播放。 */ roomMic = $state(false);
  /** 畫面比聲音晚出現多少毫秒；歌詞、音高與影片提前這麼多。 */ screenDelay = $state(0);
  nativeMonitor = $state<MonitorMode | undefined>(undefined);
  readyAt = $state(0);
  held = $state(false);
  resultAt = $state(0);
  /** 練習：循環中的句子索引、目前是示範還是演唱、上一遍的結果。 */
  practice = $state.raw<{
    line: number;
    guided: boolean;
    listen: boolean;
    take: Take | null;
    rounds: number;
  } | null>(null);
  /** 每句判定，畫面用來顯示文字。 */
  onjudge: ((part: Part, judge: Judge) => void) | null = null;
  private off: (() => void)[] = [];
  private item: QueueItem | null = null;
  /** 這首歌開始時決定要不要評分。重試或換引擎時沿用。 */ private judged: {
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
  /** 引擎手上那份譜面的位移 */ private sent = 0;
  /** 目前這份譜面套用位移之前的樣子 */ private raw: Chart | null = null;
  /** 引擎手上那份譜面 */ private given: { raw: Chart | null; chart: Chart | null } = {
    raw: null,
    chart: null,
  };
  /** 連線中斷時唱到哪裡 */ private lostAt: number | null = null;
  private saveLater?: ReturnType<typeof setTimeout>;
  private startAt = 0;
  /** 這首歌會錄音的歌手 */ private agreed = new Set<string>();
  /** 目前譜面的接力分配 */ private plan = '';
  private fxAt = -1e4;
  private pullLater?: ReturnType<typeof setTimeout>;

  /** `mics: false` 時不開麥克風，只用外部送來的音高（示範模式）。 */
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
    // 主機實際採用的監聽方式（已考慮接線），所有人都讀得到；沒有原生引擎時是 null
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
        // 設定可能比麥克風晚到。還沒開麥克風時只給延遲，不觸發授權提示
        const e = this.engine;
        if (e instanceof BrowserEngine)
          void e.setMics(e.micOptions.mics.length ? this.micOpts : { ...this.micOpts, mics: [] });
      }
    } catch {
      /* 只有擁有者讀得到，其他人用預設值 */
    }
  }
  /** 所有人共用一路收音，分不出誰在唱：只算一次，每個人得到同一個分數。 */
  /** 這首歌把兩支麥克風對調，只用在這個瀏覽器自己的麥克風。 */ swappedFor = $state<string | null>(
    null,
  );
  /** 兩個人拿反了麥克風時對調；null 為不需要或不能。 */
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
  /** 可以在這個畫面換演唱者。線上房間裡每個人各自演唱，不從這裡換。 */
  /** 這首歌正在錄誰的聲音。 */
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
  /** 主機沒有設定麥克風、只用這個瀏覽器的麥克風時，在這裡決定這首歌要不要共用；值是待唱項目的 id。 */
  sharedFor = $state<string | null>(null);
  /** 分不出誰在唱，所有人同一個分數。接力照句子分得出來。 */
  get joined() {
    return this.shared && !this.relay && this.singers.length > 1;
  }
  /** 交給引擎評分的人。 */
  private get voices() {
    return this.joined ? this.singers.slice(0, 1) : this.singers;
  }
  /** 每個人同時唱同一首歌的線上房間。 */
  readonly together = $derived(room.room?.mode === 'together');
  /** 這首歌我不唱，只看和聽。 */
  readonly watching = $derived(
    this.together &&
      !!room.current &&
      !room.current.singers.some((s) => s.member_id === room.memberId),
  );
  /** 旁觀時伴奏的 Key：照聽得到的人唱的 Key，大家不同時用最多人的。 */
  readonly watchKey = $derived(this.watching ? heardKey(room.room!, rtc.hearing) : null);
  /** 這位歌手聽到的伴奏是什麼 Key。 */
  private keyOf(part: Part) {
    const id = this.singers.find((s) => s.part === part)?.memberId;
    return this.together && id && id !== room.memberId
      ? (room.room?.members.find((m) => m.id === id)?.key ?? 0)
      : (room.transport?.key ?? 0);
  }
  /** 一起唱時自己最後用的 Key。換歌後房間就不記得了。 */ private sungKey = 0;
  readonly turns = $derived(this.relay && this.prep ? turnsOf(this.prep.chart) : []);
  /** 接力時輪到誰、下一位是誰、還有幾秒。 */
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
  /** 全隊總分，依每個人唱的長度加權。 */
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

  // ---- 反應式接線 ----
  private effects() {
    // 沒有權限當主畫面時改為觀看
    // 之前離開過本機房間：開啟舞台就是要回來用它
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
    // 主機關閉或開啟麥克風：不在演唱中才套用。關閉錄音則立即停止，已經錄下的也不上傳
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
    // 演唱者或麥克風改變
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
    // 一起唱：旁觀時不開麥克風，別人的歌聲移到我聽到的 Key；等待室要告訴大家這裡載入了多少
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
    // 防嘯叫：房間的設定交給引擎，每次偵測到時通知一次
    const guard = $derived(room.room?.feedback?.setting ?? null),
      howl = $derived(!!room.room?.feedback?.active.length || this.st.mics.some((m) => m.feedback));
    $effect(() => {
      const e = this.engine;
      if (e instanceof BrowserEngine) e.setGuard(guard);
    });
    $effect(() => {
      if (howl) untrack(() => this.notice('guard', t('stage.howl'), null));
    });
    // 點歌通知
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
  /** 音檔中途讀取失敗或音訊引擎停止：畫面提供重試與切歌，房間停在原地。 */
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

  // ---- 歌曲 ----
  /** 目前歌曲改變：先交出上一首的成績，再載入新的。 */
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
    // 切歌時先淡出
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
    // 中途加入時從房間目前的位置開始。先記下來，載入期間回報的就是這個位置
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
      /* 載入時引擎會先清掉上一首的錄音設定 */ await up;
      this.consent();
    } catch (err) {
      if (run === this.run) {
        console.error('[stage] load', err);
        this.problem = 'audio';
      }
    }
  }
  /** 微調歌詞時間（正值較晚）。立即生效；有權限的人稍後存進歌曲。 */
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
  /** 歌詞或音符在演唱中更新（例如背景處理完成、別人存檔）。只改位移時評分不中斷。 */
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
  /** 把目前的演唱者與譜面交給引擎，評分重新開始。`keep`：換人或換麥克風，沒有變動的人成績不中斷。 */
  private sing(keep = false) {
    const chart = this.shownChart(),
      opts = { scoring: this.scored, shared: this.shared };
    // 只微調過時間的譜面算同一份：引擎繼續用原本那份加上位移
    if (keep && same(this.raw, this.given.raw)) {
      this.engine?.setSingers(this.voices, this.given.chart, { ...opts, keep: true });
      return;
    }
    this.sent = this.offset;
    this.given = { raw: this.raw, chart };
    this.engine?.setSingers(this.voices, chart, opts);
  }
  /** 這首歌要不要評分。 */
  private scores(item: QueueItem | null) {
    return (
      item?.song.mode !== 'simple' &&
      item?.scoring !== false &&
      session.info?.features.scoring !== false
    );
  }
  /** 開始前改了要不要評分。唱到一半才改的，下一首才算。 */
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
  /** 重新決定誰唱什麼、用哪支麥克風。 */
  private recast(force = false) {
    const r = room.room,
      item = room.current;
    if (!r || !item || item.id !== this.item?.id || (!this.chart && !force)) return;
    // 譜面與接力的分配在這裡合在一起；句數對不上時當作沒有接力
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
  /** 畫誰的音高線。一起唱時只畫自己的；旁觀才看得到每個人。 */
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
      // 從成績畫面重唱同一首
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
  /** 這首歌播不出來：提早結束時沒有成績可以等，直接回報。 */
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
    if (this.together && !item.singers.some((s) => s.member_id === room.memberId)) return; // 旁觀的人沒有成績要交
    const got: { singer: Singer; score: ScoreResult | null }[] = this.scored
        ? (await e.finish()).filter((x) => x.score.coverage > 0)
        : [],
      list = partial ? got.filter((x) => x.score!.coverage >= 0.5) : got;
    if (partial && !list.length) return; // 不評分的歌送出空的結果，伺服器直接進下一首
    const all = this.joined
      ? list.flatMap(({ score }) => this.singers.map((singer) => ({ singer, score })))
      : list;
    const takes = this.agreed.size ? ((await e.voices?.()) ?? []) : [];
    if (!this.scored)
      for (const singer of this.singers)
        if (takes.some((x) => x.people.includes(singer.profile?.id ?? '')))
          all.push({ singer, score: null }); // 沒有分數也要有紀錄，錄音才有地方放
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

  // ---- 錄音 ----
  /** 這首歌的錄音開關與退出的人，和伺服器的規則相同。沒有登入的人沒有成績可以放錄音，所以不錄。 */
  private consent() {
    const i = room.current;
    if (!this.item || i?.id !== this.item.id) return; // 已經換到下一首，上一首的成績可能還沒交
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
  /** 每份錄音上傳一次；共用麥克風的人用同一份。成績由伺服器寫入後才收得到，先問到了再傳：傳到一半被拒絕時，瀏覽器常常看不到原因。 */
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
          // 成績畫面收到時錄音還沒傳完，傳完才有得聽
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

  // ---- 播放狀態 ----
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
  /** 連線中斷。歌曲在這裡繼續播，記下位置，重新連上時才分得出「停在那裡的舊位置」與「有人跳段」。 */
  private cut() {
    if (this.role === 'host' && this.engine?.playing && !this.done)
      this.lostAt ??= this.engine.position();
  }
  /** 重新連上後收到的第一個位置是不是伺服器停住的舊位置。是的話以這裡為準，不往回跳。 */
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
  /** 等待室：每載入一成說一次。剩下的一定來得及時就算準備好了，不必等整首下載完。 */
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
  /** 主動離開舞台：先淡出，再告訴房間已經暫停在這裡。重新整理頁面不算離開，會自己接著播。 */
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
  /** 每個畫面呼叫一次，回傳喇叭此刻的位置。開唱前的空檔是負的。 */
  tick(): number {
    const p =
      (this.engine?.position() ?? 0) + (this.engine?.playing ? this.screenDelay * this.rate : 0);
    const shown = Math.max(0, p);
    if (Math.abs(shown - this.pos) > 160) this.pos = shown;
    return p;
  }
  /** 待機畫面的「再唱一次」：一小時內最後播完或切掉的歌。 */
  get lastSung(): QueueItem | null {
    const h = room.room?.history?.[0];
    return h && socket.now() - h.finished_at < 3_600_000 ? h.item : null;
  }
  /** 用同樣的歌手與 Key 重新開始。 */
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
  /** 能不能播放、暫停、變調、變速、混音、補原唱。線上房間的來賓只能調自己點或正在唱的歌。 */
  get adjust() {
    return party.can.adjust;
  }
  /** 變調、混音、補原唱。一起唱時只影響自己，所以每個人都能調；旁觀的人聽的是歌手的 Key。 */
  get tunable() {
    return party.can.tune;
  }
  /** 播放的限制看階段：成績畫面等同切歌。 */
  get play() {
    return party.can.play;
  }
  /** 切歌、重唱、跳段、循環。成員在自己裝置上的舞台也要照派對規則。 */
  get disrupt() {
    return party.can.disrupt;
  }
  seek(ms: number) {
    if (this.disrupt) room.send({ type: 'seek', position_ms: Math.max(0, ms) });
  }
  /** 讓瀏覽器准許出聲，不碰麥克風。 */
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

  // ---- 麥克風 ----
  /** 主機的麥克風開關。`fresh`：剛換到新的歌；否則演唱中與上一首還沒交出成績時先不動。 */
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
  /** 使用者在瀏覽器改成允許時會通知，要留著才收得到。 */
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
    if ((p?.state === 'granted' || rtc.mic === 'on') && this.engine === e)
      await e.setMics(this.micOpts); // 有些瀏覽器每次都回答「要詢問」，但通話已經開著麥克風就是允許了
  }
  /** 線上房間輪到自己唱，麥克風卻沒有開。開唱後也要看得到按鈕，否則整首歌都沒有分數。 */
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
  /** 這台裝置自己存的設定優先，其次是系統設定裡的麥克風，最後是預設麥克風。 */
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
  /** 這支麥克風在伺服器的設定，手機遙控也看得到；沒有就是只屬於這台裝置。 */
  serverMic(i: number) {
    const id = this.role === 'host' ? this.micSlots[i]?.id : null;
    return id ? (room.room?.mics.find((m) => m.id === id) ?? null) : null;
  }
  /** 目前套用的效果：伺服器的設定、登入者自己的偏好、這台裝置的設定。 */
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
  /** 手機或其他裝置改了麥克風，或伺服器套用歌手自己的效果時跟著更新。不寫回本機設定。 */
  private pullMics() {
    const e = this.engine;
    if (!(e instanceof BrowserEngine)) return;
    clearTimeout(this.pullLater);
    const wait = 600 - (performance.now() - this.fxAt);
    if (wait > 0) {
      this.pullLater = setTimeout(() => this.pullMics(), wait);
      return;
    } // 正在拖曳時不要被伺服器回傳的舊值拉回去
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

  // ---- 練習 ----
  /** 練習一句：循環、可放慢，奇數遍示範、偶數遍自己唱。 */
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

  // ---- 雜項 ----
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
        /* 省電模式或非安全連線 */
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
