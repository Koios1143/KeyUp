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

/** The room last joined, to return to it after a reload. null is the local room. */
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
/**
 * This tab left the local room on purpose and does not rejoin automatically, even after a reload.
 */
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
    /* Private browsing */
  }
};
/** Wait at most this long after a request; if it appears later than that, no longer announce it. */
const CONFIRM_MS = 10_000;
const save = (x: Saved | null) => {
  try {
    if (x) localStorage.setItem(SAVED, JSON.stringify(x));
    else localStorage.removeItem(SAVED);
  } catch {
    /* Private browsing */
  }
};

/**
 * The current room. The server is the only source of truth; actions only send messages and state
 * updates when the broadcast comes back.
 */
class RoomState {
  room = $state<Room | null>(null);
  memberId = $state<string | null>(null);
  online = $state(false);
  /**
   * Whether the current or just-left room is this host's local room; null means the server has not
   * replied yet.
   */
  local = $state<boolean | null>(true);
  /** Error code when the server refuses the join. */
  refused = $state<string | null>(null);
  /**
   * Connection servers for this room, provided by the server on joining; only signed-in people get
   * TURN credentials.
   */
  ice = $state.raw<IceServer[] | null>(null);
  /** Called on removal or room closure, to stop the call and microphone. */
  ondropped: () => void = () => {};
  /**
   * Asked first when a requested song appears in the queue; returning true means it was already
   * announced another way, so no notice is shown.
   */
  onqueued: (item: QueueItem) => boolean = () => false;
  private closing = false;
  /** Connecting has started. The demo site has no server, so it stays false. */
  private live = false;
  get queue(): QueueItem[] {
    return this.room?.queue ?? [];
  }
  get current(): QueueItem | null {
    return this.room?.current ?? null;
  }
  /** The song that will be sung next. Ones still preparing are skipped. */
  get next(): QueueItem | null {
    return this.queue.find((q) => !q.job_id) ?? null;
  }
  get transport(): Transport | null {
    return this.heard;
  }
  /**
   * When singing together, each person changes only the volume, fill-in and guide vocals they hear,
   * without going through the server. After a song change only the volume is kept.
   */
  private own = $state.raw<{
    item: string | null;
    mix: Partial<Transport['mix']>;
    fill_in?: boolean;
    guide_voice?: Transport['guide_voice'];
  }>({ item: null, mix: {} });
  /**
   * How this device actually plays. When singing together everyone decides key and mix for
   * themselves; the rest follows the room.
   */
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
  /** Your own data in this room. */
  readonly self = $derived(this.room?.members.find((m) => m.id === this.memberId) ?? null);
  /**
   * Which device this user sings on: when the phone is only a remote, it is the one with a stage
   * open under the same account.
   */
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
  /** Handle here the commands that concern only this device. Returns whether it was handled. */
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
  /** The gap before singing starts counts as the beginning. */
  position() {
    const x = this.transport;
    if (!x) return 0;
    return Math.max(0, x.playing ? x.position_ms + (socket.now() - x.at) * x.rate : x.position_ms);
  }
  /**
   * Not in any room. Actions at this time are not sent, nor kept to send after joining the next
   * room.
   */
  private get outside() {
    return !!this.refused && !this.room;
  }
  /** Why no room is joined. */
  get why() {
    return t(this.refused === 'feature_disabled' ? 'remote.off_by_host' : 'remote.not_joined');
  }
  send(m: ClientMessage) {
    if (this.keep(m)) return;
    // Ready and loading progress are wrong once their moment has passed, so they are not kept for
    // sending after reconnecting; loading progress is reported again after connecting.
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
  /** Listen for error codes returned by the server. */
  onerror(f: (code: string) => void) {
    this.watchers.add(f);
    return () => {
      this.watchers.delete(f);
    };
  }
  private watchers = new Set<(code: string) => void>();
  /** Returns whether it was sent. */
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
    // Requesting a song after leaving means wanting to come back
    if (this.refused === 'left') this.comeBack();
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
  /**
   * Requests sent but not yet seen in the queue. The server may refuse (limit reached, queue
   * locked), so "Added" is said only once it is seen.
   */
  private awaited: {
    song: string;
    title: string;
    key: 'songs.queued' | 'songs.queued_next';
    until: number;
    /** Nothing was playing or queued at the time of the request, so it starts right away */
    first: boolean;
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
          /* Already on the stage or about to be, which shows this song directly */
          if (n && this.onqueued(x)) continue;
          toast(t(n ? a.key : 'songs.queued_now', { title: a.title, n }));
        }
      }
  }
  /**
   * Just connected: songs requested by others during the disconnection do not count, and resent
   * requests start waiting now.
   */
  private rejoined() {
    this.known = new Set(this.items.map((x) => x.id));
    const until = performance.now() + CONFIRM_MS;
    for (const a of this.awaited) a.until = until;
  }
  private blockedAt = -Infinity;
  /**
   * Playback controls pressed while disconnected are not resent; say so once (dragging a slider
   * fires repeatedly).
   */
  private blocked() {
    const now = performance.now();
    if (now - this.blockedAt < 4000) return;
    this.blockedAt = now;
    toast(t('common.not_sent'), 'bad');
  }
  /**
   * Join the given room code; null is the local room. name is only for guests who are not signed
   * in.
   */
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
  /**
   * Signing out or switching accounts: end the connection, call and microphone of the old identity
   * at once.
   */
  hangUp() {
    if (!this.live) return;
    this.ondropped();
    socket.end();
    this.awaited = [];
    this.room = null;
    this.memberId = null;
    this.ice = null;
  }
  /**
   * Return to the same room with the current sign-in state so permissions change with it. Stay put
   * if removed, the room is closed or you left yourself.
   */
  rejoin() {
    if (
      this.live &&
      this.refused !== 'left' &&
      this.refused !== 'removed_from_room' &&
      this.refused !== 'room_closed'
    )
      socket.reconnect({ room: socket.hello.room });
  }
  /**
   * Leave the local room. Stay put; reconnect only on pressing "Rejoin" or joining another room.
   */
  leave() {
    this.hangUp();
    this.room = null;
    this.memberId = null;
    this.refused = 'left';
    socket.bar();
    markLeft(true);
  }
  /** Return to the local room just left. */
  comeBack() {
    markLeft(false);
    this.refused = null;
    this.rejoin();
  }
  /** After the room code is renewed, reconnecting and reloading use the new code. */
  private follow(r: Room) {
    const h = socket.hello;
    if (h.room && h.room !== r.code && /^\d+$/.test(h.room)) {
      h.room = r.code;
      save({ code: r.code, name: h.name, local: r.is_local });
    }
  }
  /** Close the current online room. The server notifies everyone. */
  close() {
    this.closing = true;
    this.send({ type: 'close_room' });
  }
  /**
   * Removed by the room host, or the room closed. Stay put and explain why, without joining another
   * room automatically.
   */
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
  /**
   * The host turned off the phone remote. The server no longer accepts this device until the user
   * retries or the host turns it back on.
   */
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
      // The last online room has closed: return to the local room.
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
      // A close code follows right after, and dropped explains it.
      if (m.error.code === 'removed_from_room' || m.error.code === 'room_closed') return;
      if (m.error.code === 'not_found' && !this.memberId) return;
      // An outside guest who has not entered the room code yet: the page asks for it, so this is
      // not an error.
      if (m.error.code === 'room_code_required' && !this.memberId && !socket.hello.room) return;
      // Not signed in yet or just signed out: not an error; the page asks them to sign in.
      if (m.error.code === 'unauthorized' && !this.memberId && !getToken()) return;
      // The connection may close right after a feature is disabled, and shutOut explains it.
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
