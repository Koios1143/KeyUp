import type {
  ClientKind,
  ClientMessage,
  IceServer,
  QueueItem,
  Relay,
  Room,
  SingerSlot,
  Song,
  Transport,
} from '../api/types';
import { getToken } from '../api/client';
import { codeText } from '../api/error';
import { t } from '../i18n';
import { toast } from './toast.svelte';
import { socket } from './socket';

/** 上次加入的房間，重新整理後回到同一間。null 為本機房間。 */
const SAVED = 'kara_room';
type Saved = { code: string; name: string | null; local?: boolean };
const load = (): Saved | null => {
  try {
    const x = JSON.parse(localStorage.getItem(SAVED) ?? 'null');
    return x && typeof x.code === 'string'
      ? {
          code: x.code,
          name: typeof x.name === 'string' ? x.name : null,
          ...(typeof x.local === 'boolean' ? { local: x.local } : {}),
        }
      : null;
  } catch {
    return null;
  }
};
/** 這個分頁主動離開了本機房間，重新整理後也不自動加入。 */
const LEFT = 'kara_left';
const hasLeft = () => {
  try {
    return sessionStorage.getItem(LEFT) === '1';
  } catch {
    return false;
  }
};
const markLeft = (on: boolean) => {
  try {
    if (on) sessionStorage.setItem(LEFT, '1');
    else sessionStorage.removeItem(LEFT);
  } catch {
    /* 私密瀏覽 */
  }
};
/** 點歌後最多等這麼久；更晚才出現的不再說明。 */
const CONFIRM_MS = 10_000;
const save = (x: Saved | null) => {
  try {
    if (x) localStorage.setItem(SAVED, JSON.stringify(x));
    else localStorage.removeItem(SAVED);
  } catch {
    /* 私密瀏覽 */
  }
};

/** 目前房間。唯一來源是伺服器；操作只送訊息，等廣播回來才更新。 */
class RoomState {
  room = $state<Room | null>(null);
  memberId = $state<string | null>(null);
  online = $state(false);
  /** 目前或剛離開的房間是不是這台主機的本機房間；null 代表伺服器還沒回覆。 */
  local = $state<boolean | null>(true);
  /** 伺服器拒絕加入時的錯誤代碼。 */
  refused = $state<string | null>(null);
  /** 這個房間的連線伺服器，由伺服器在加入時提供；登入的人才有 TURN 帳號密碼。 */
  ice = $state.raw<IceServer[] | null>(null);
  /** 被請離或房間關閉時呼叫，讓通話與麥克風停止。 */
  ondropped: () => void = () => {};
  /** 點的歌出現在清單上時先問這裡；回傳 true 代表已經用別的方式說明，不再顯示提示。 */
  onqueued: (item: QueueItem) => boolean = () => false;
  private closing = false;
  /** 已開始連線。示範網站沒有伺服器，一直是 false。 */ private live = false;
  get queue(): QueueItem[] {
    return this.room?.queue ?? [];
  }
  get current(): QueueItem | null {
    return this.room?.current ?? null;
  }
  /** 接下來會唱的歌。還在準備的會先跳過。 */
  get next(): QueueItem | null {
    return this.queue.find((q) => !q.job_id) ?? null;
  }
  get transport(): Transport | null {
    return this.heard;
  }
  /** 一起唱時每個人只改自己聽到的音量、補唱與導唱，不經過伺服器。換歌後只留下音量。 */
  private own = $state.raw<{
    item: string | null;
    mix: Partial<Transport['mix']>;
    fill_in?: boolean;
    guide_voice?: Transport['guide_voice'];
  }>({ item: null, mix: {} });
  /** 這台裝置實際播放的方式。一起唱時 Key 與混音每個人自己決定，其他照房間。 */
  private readonly heard = $derived.by<Transport | null>(() => {
    const r = this.room,
      tr = r?.transport;
    if (!r || !tr) return null;
    if (r.mode !== 'together') return tr;
    const o = this.own,
      same = o.item === (r.current?.id ?? null),
      { instrumental, mic } = o.mix,
      kept = {
        ...(instrumental === undefined ? {} : { instrumental }),
        ...(mic === undefined ? {} : { mic }),
      };
    return {
      ...tr,
      key: this.singer?.key ?? tr.key,
      mix: { ...tr.mix, ...(same ? o.mix : kept) },
      fill_in: (same ? o.fill_in : undefined) ?? tr.fill_in,
      guide_voice: same && o.guide_voice !== undefined ? o.guide_voice : tr.guide_voice,
    };
  });
  /** 自己在這個房間裡的資料。 */
  readonly self = $derived(this.room?.members.find((m) => m.id === this.memberId) ?? null);
  /** 我是用哪一台唱：手機只是遙控時，是同一個帳號開著舞台的那台。 */
  private readonly singer = $derived.by(() => {
    const me = this.self;
    return me?.kind !== 'remote' || !me.profile
      ? me
      : (this.room?.members.find(
          (m) =>
            m.connected &&
            (m.kind === 'stage' || m.kind === 'singer') &&
            m.profile?.id === me.profile!.id,
        ) ?? me);
  });
  /** 只跟這台裝置有關的指令，在這裡處理掉。回傳有沒有處理。 */
  private keep(m: ClientMessage): boolean {
    if (this.room?.mode !== 'together') return false;
    const item = this.room.current?.id ?? null,
      tr = this.heard,
      o = this.own.item === item ? this.own : { item, mix: this.own.mix };
    if (m.type === 'set_mix') this.own = { ...o, item, mix: { ...m.mix } };
    else if (m.type === 'set_fill_in')
      this.own = { ...o, item, mix: { ...tr?.mix }, fill_in: m.on };
    else if (m.type === 'set_guide_voice')
      this.own = { ...o, item, mix: { ...tr?.mix }, guide_voice: m.voice };
    else return false;
    return true;
  }
  /** 開唱前的空檔算在開頭。 */
  position() {
    const x = this.transport;
    if (!x) return 0;
    return Math.max(0, x.playing ? x.position_ms + (socket.now() - x.at) * x.rate : x.position_ms);
  }
  /** 沒有加入任何房間。這時的操作不會送出，也不會留到加入下一個房間才送。 */
  private get outside() {
    return !!this.refused && !this.room;
  }
  /** 沒有加入房間的原因。 */
  get why() {
    return t(this.refused === 'feature_disabled' ? 'remote.off_by_host' : 'remote.not_joined');
  }
  send(m: ClientMessage) {
    if (this.keep(m)) return;
    // 準備與載入進度過了時機就不對，不留到重新連上才送；載入進度連上後會再回報一次。
    if (
      m.type === 'set_member' &&
      !this.online &&
      (m.ready != null || m.watching != null || m.loaded != null)
    ) {
      if (m.loaded == null) this.blocked();
      return;
    }
    if (!this.outside) socket.send(m);
    else if (m.type.startsWith('enqueue')) toast(this.why, 'bad');
  }
  /** 監聽伺服器回傳的錯誤代碼。 */
  onerror(f: (code: string) => void) {
    this.watchers.add(f);
    return () => {
      this.watchers.delete(f);
    };
  }
  private watchers = new Set<(code: string) => void>();
  /** 回傳有沒有送出。 */
  enqueue(
    song: Pick<Song, 'id' | 'title'> & { away?: boolean },
    opts: {
      next?: boolean;
      key?: number | null;
      singers?: SingerSlot[];
      relay?: Relay | null;
      record?: boolean | null;
      reactions?: boolean | null;
    } = {},
  ) {
    if (this.room?.members.find((m) => m.id === this.memberId)?.kind === 'viewer') {
      toast(t('queue.reason.viewer'), 'bad');
      return false;
    }
    if (this.refused === 'left') this.comeBack(); // 離開後又點歌，就是要回來
    if (this.outside) {
      toast(this.why, 'bad');
      return false;
    }
    this.expect(song.id, song.title, opts.next ? 'songs.queued_next' : 'songs.queued');
    this.send({
      type: 'enqueue',
      song_id: song.id,
      key: opts.key ?? null,
      next: opts.next ?? false,
      singers: opts.singers ?? [],
      relay: opts.relay ?? null,
      record: opts.record ?? null,
      reactions: opts.reactions ?? null,
    });
    queueMicrotask(() => this.settle());
    return true;
  }
  /** 送出但還沒在清單裡看到的點歌。伺服器可能拒絕（已達上限、清單鎖定），看到了才說「已點」。 */
  private awaited: {
    song: string;
    title: string;
    key: 'songs.queued' | 'songs.queued_next';
    until: number;
    /** 點的時候沒有歌在播放或排隊，會馬上開始 */ first: boolean;
  }[] = [];
  private known = new Set<string>();
  private get items() {
    const c = this.current;
    return c ? [c, ...this.queue] : this.queue;
  }
  private expect(song: string, title: string, key: 'songs.queued' | 'songs.queued_next') {
    if (!this.awaited.length) this.known = new Set(this.items.map((x) => x.id));
    if (!this.online) toast(t('common.sent_later', { title }));
    this.awaited.push({
      first: !this.items.length,
      song,
      title,
      key,
      until: this.online ? performance.now() + CONFIRM_MS : Infinity,
    });
  }
  private settle() {
    const now = performance.now();
    this.awaited = this.awaited.filter((a) => a.until > now);
    if (!this.awaited.length) return;
    for (const x of this.items)
      if (!this.known.has(x.id)) {
        this.known.add(x.id);
        const i = this.awaited.findIndex((a) => a.song === x.song.id);
        if (i >= 0) {
          const [a] = this.awaited.splice(i, 1),
            n = this.queue.findIndex((y) => y.id === x.id) + 1;
          if (
            a.first &&
            (location.pathname === '/stage' ||
              document.documentElement?.classList?.contains('no-chrome'))
          )
            continue;
          /* 已在舞台或正要進去，會直接顯示這首歌 */ if (n && this.onqueued(x)) continue;
          toast(t(n ? a.key : 'songs.queued_now', { title: a.title, n }));
        }
      }
  }
  /** 剛連上：斷線期間別人點的歌不算，補送的點歌從現在開始等。 */
  private rejoined() {
    this.known = new Set(this.items.map((x) => x.id));
    const until = performance.now() + CONFIRM_MS;
    for (const a of this.awaited) a.until = until;
  }
  private blockedAt = -Infinity;
  /** 斷線時按的播放控制不會補送，說明一次就好（拖曳滑桿會連續觸發）。 */
  private blocked() {
    const now = performance.now();
    if (now - this.blockedAt < 4000) return;
    this.blockedAt = now;
    toast(t('common.not_sent'), 'bad');
  }
  /** 加入指定房號；null 為本機房間。name 只供沒有登入的訪客使用。 */
  enter(code: string | null, opts: { name?: string | null; kind?: ClientKind } = {}) {
    save(code ? { code, name: opts.name ?? null } : null);
    this.awaited = [];
    this.refused = null;
    this.room = null;
    this.memberId = null;
    this.ice = null;
    this.closing = false;
    this.local = code ? null : true;
    socket.reconnect({
      room: code,
      name: opts.name ?? null,
      ...(opts.kind ? { kind: opts.kind } : {}),
    });
  }
  /** 登出或換帳號：立刻結束原本身分的連線、通話與麥克風。 */
  hangUp() {
    if (!this.live) return;
    this.ondropped();
    socket.end();
    this.awaited = [];
    this.room = null;
    this.memberId = null;
    this.ice = null;
  }
  /** 用現在的登入狀態回到同一個房間，權限才會跟著改變。被請離、房間已關閉或自己離開時留在原地。 */
  rejoin() {
    if (
      this.live &&
      this.refused !== 'left' &&
      this.refused !== 'removed_from_room' &&
      this.refused !== 'room_closed'
    )
      socket.reconnect({ room: socket.hello.room });
  }
  /** 離開本機房間。留在原地，按「重新加入」或加入其他房間才會再連線。 */
  leave() {
    this.hangUp();
    this.room = null;
    this.memberId = null;
    this.refused = 'left';
    socket.bar();
    markLeft(true);
  }
  /** 回到剛離開的本機房間。 */
  comeBack() {
    markLeft(false);
    this.refused = null;
    this.rejoin();
  }
  /** 房號換新後，重新連線與重新整理都用新的房號。 */
  private follow(r: Room) {
    const h = socket.hello;
    if (h.room && h.room !== r.code && /^\d+$/.test(h.room)) {
      h.room = r.code;
      save({ code: r.code, name: h.name, local: r.is_local });
    }
  }
  /** 關閉目前的線上房間。伺服器會通知所有人。 */
  close() {
    this.closing = true;
    this.send({ type: 'close_room' });
  }
  /** 被主持人請離，或房間關閉。留在原地說明原因，不自動加入其他房間。 */
  dropped(code: 'removed_from_room' | 'room_closed') {
    const mine = this.closing && code === 'room_closed';
    this.ondropped();
    this.online = false;
    if (mine) {
      this.enter(null, { kind: 'remote' });
      toast(t('room.closed_done'));
      return;
    }
    save(null);
    this.closing = false;
    this.room = null;
    this.memberId = null;
    this.ice = null;
    this.refused = code;
    if (!/^\/(room|remote|stage)/.test(location.pathname)) toast(t(`error.${code}`), 'bad');
  }
  /** 主機關閉了手機遙控。伺服器不再接受這台裝置，直到使用者重試或主機重新開啟。 */
  shutOut() {
    this.ondropped();
    this.online = false;
    this.awaited = [];
    this.room = null;
    this.memberId = null;
    this.ice = null;
    this.refused = 'feature_disabled';
    if (!/^\/(room|remote|stage)/.test(location.pathname)) toast(t('remote.off_by_host'), 'bad');
  }
  start() {
    this.live = true;
    const last = load();
    if (last && !socket.hello.room)
      Object.assign(socket.hello, { room: last.code, name: last.name });
    if (socket.hello.room)
      this.local = last?.code === socket.hello.room ? (last.local ?? null) : null;
    socket.onblocked = () => this.blocked();
    socket.onstatus = (up) => {
      this.online = up;
      if (up) this.refused = null;
    };
    socket.onrefused = (code) => {
      if (code === 'removed_from_room' || code === 'room_closed') {
        this.dropped(code);
        return;
      }
      if (code === 'feature_disabled') {
        this.shutOut();
        return;
      }
      this.online = false;
      this.refused = code;
      // 上次的線上房間已關閉：回到本機房間。
      if (code === 'not_found' && socket.hello.room) {
        const gone = socket.hello.room;
        this.enter(null);
        toast(t('room.gone', { code: gone }), 'bad');
      }
    };
    socket.on('welcome', (m) => {
      markLeft(false);
      this.room = m.room;
      this.memberId = m.member_id;
      this.ice = m.ice_servers ?? null;
      this.local = m.room.is_local;
      this.rejoined();
      this.follow(m.room);
      if (socket.hello.room)
        save({ code: socket.hello.room, name: socket.hello.name, local: m.room.is_local });
    });
    socket.on('room_state', (m) => {
      this.room = m.room;
      this.follow(m.room);
      this.settle();
    });
    socket.on('transport', (m) => {
      if (this.room) this.room.transport = m.transport;
    });
    socket.on('error', (m) => {
      for (const f of this.watchers) f(m.error.code);
      this.awaited.shift();
      // 接著就會收到關閉代碼，由 dropped 說明。
      if (m.error.code === 'removed_from_room' || m.error.code === 'room_closed') return;
      if (m.error.code === 'not_found' && !this.memberId) return;
      // 還沒輸入房號的外部訪客：頁面會請他輸入，不是錯誤。
      if (m.error.code === 'room_code_required' && !this.memberId && !socket.hello.room) return;
      // 還沒登入或剛登出：不是錯誤，頁面會請他登入。
      if (m.error.code === 'unauthorized' && !this.memberId && !getToken()) return;
      // 功能停用後可能緊接著關閉連線，由 shutOut 說明。
      if (m.error.code === 'feature_disabled') {
        setTimeout(() => {
          if (this.refused !== 'feature_disabled') toast(t('error.feature_disabled'), 'bad');
        }, 300);
        return;
      }
      const n = m.error.code === 'queue_limit' ? m.error.limit : undefined;
      toast(
        m.error.code === 'queue_limit' && !getToken()
          ? t('remote.limit_shared')
          : n
            ? t(n.personal ? 'remote.limit_personal' : 'remote.limit', { max: n.max })
            : codeText(m.error),
        'bad',
      );
    });
    if (hasLeft()) {
      this.refused = 'left';
      socket.bar();
    } else socket.connect();
  }
}
export const room = new RoomState();
