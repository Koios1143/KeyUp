import { BASE, getToken } from '../api/client';
import type { ClientKind, ClientMessage, ServerMessage } from '../api/types';

type Msg<T extends ServerMessage['type']> = Extract<ServerMessage, { type: T }>;
const CLIENT_KEY = 'kara_client',
  make = () =>
    Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) =>
      b.toString(16).padStart(2, '0'),
    ).join('');
/**
 * One reconnect code per tab: the same member_id is kept across reloads and sign-ins, and a new one
 * is used after signing out. Written back only when leaving the page, so a duplicated tab does not
 * get the same code.
 */
export let CLIENT = (() => {
  if (typeof sessionStorage === 'undefined') return make();
  let id = '';
  try {
    id = sessionStorage.getItem(CLIENT_KEY) ?? '';
    sessionStorage.removeItem(CLIENT_KEY);
    addEventListener('pagehide', () => {
      try {
        sessionStorage.setItem(CLIENT_KEY, CLIENT);
      } catch {
        /* Ignore */
      }
    });
  } catch {
    /* Private browsing */
  }
  return id || make();
})();
/**
 * Close codes that should not reconnect automatically: join refused, sign-in expired, removed, room
 * closed.
 */
const REFUSED = new Set([4400, 4401, 4403, 4410]);
/**
 * Messages held during a disconnection and resent after reconnecting: requests, results and this
 * device's own settings. Other actions (playback, skipping, queue changes) are wrong once their
 * moment has passed, so they are dropped.
 */
const KEPT = new Set<ClientMessage['type']>([
  'enqueue',
  'enqueue_playlist',
  'finished',
  'save_queue',
  'set_member',
  'set_mic_fx',
  'set_mic_gain',
  'set_phone_mic',
  'assign_mic',
  'signal',
]);
/** These are sent constantly anyway, so losing some needs no explanation. */
const QUIET = new Set<ClientMessage['type']>(['ping', 'position', 'pitch', 'live', 'reaction']);
const PING_MS = 4000,
  /** This many unanswered pings in a row counts as disconnected (8 to 12 seconds) */
  MISSED = 2,
  /** How long to wait to confirm the connection after waking up or switching networks */
  PROBE_MS = 3000,
  OPEN_MS = 10_000;
/** A WebSocket that reconnects automatically and estimates the offset from server time. */
export class Socket {
  private ws: WebSocket | null = null;
  private handlers = new Map<string, Set<(m: never) => void>>();
  private outbox: ClientMessage[] = [];
  private tries = 0;
  private closed = false;
  /**
   * Removed, the room closed or left by yourself: connect again only after explicitly joining a
   * room
   */
  private barred = false;
  private ping?: ReturnType<typeof setInterval>;
  private again?: ReturnType<typeof setTimeout>;
  private probing?: ReturnType<typeof setTimeout>;
  /**
   * Number of sends still unanswered. Counted rather than timed, so device sleep or a background
   * tab causes no false positives
   */
  private missed = 0;
  private watching = false;
  private samples: { rtt: number; offset: number }[] = [];
  offset = 0;
  rtt = 0;
  onstatus: (up: boolean) => void = () => {};
  /**
   * The server refuses the join or asks the client to leave (room does not exist, no permission,
   * sign-in expired, removed, room closed). No automatic retry. After removal or room closure,
   * connecting again requires reconnect with a room.
   */
  onrefused: (code: string) => void = () => {};
  /** Actions taken while disconnected were not sent and will not be resent. */
  onblocked: (m: ClientMessage) => void = () => {};
  hello: { kind: ClientKind; room: string | null; name: string | null } = {
    kind: 'remote',
    room: null,
    name: null,
  };

  connect() {
    this.closed = false;
    clearTimeout(this.again);
    this.again = undefined;
    clearInterval(this.ping);
    clearTimeout(this.probing);
    this.probing = undefined;
    this.watch();
    const url = new URL(`${BASE}/ws`, location.href);
    url.protocol = url.protocol.replace('http', 'ws');
    url.searchParams.set('client', CLIENT);
    const ws = (this.ws = new WebSocket(url)),
      slow = setTimeout(() => {
        if (this.ws === ws && ws.readyState !== WebSocket.OPEN) this.lost();
      }, OPEN_MS);
    ws.onopen = () => {
      clearTimeout(slow);
      if (this.ws !== ws) return;
      this.tries = 0;
      this.missed = 0;
      // The clock may have drifted after sleep, so old measurements cannot be used
      this.samples = [];
      ws.send(
        JSON.stringify({ type: 'hello', ...this.hello, token: getToken() } satisfies ClientMessage),
      );
      for (const m of this.outbox.splice(0)) ws.send(JSON.stringify(m));
      this.onstatus(true);
      this.sync();
      clearInterval(this.ping);
      this.ping = setInterval(() => {
        if (this.missed >= MISSED) this.lost();
        else this.sync();
      }, PING_MS);
    };
    ws.onmessage = (e) => {
      // The room or identity has changed, so messages from the old connection are ignored
      if (this.ws !== ws) return;
      this.missed = 0;
      clearTimeout(this.probing);
      this.probing = undefined;
      let m: ServerMessage;
      try {
        m = JSON.parse(e.data);
      } catch {
        return;
      }
      if (m.type === 'pong') this.clock(m.t, m.server_time);
      for (const h of this.handlers.get(m.type) ?? []) h(m as never);
    };
    ws.onclose = (e) => {
      clearTimeout(slow);
      if (this.ws !== ws) return;
      clearInterval(this.ping);
      this.onstatus(false);
      if (REFUSED.has(e.code)) {
        this.outbox.length = 0;
        this.barred = e.code === 4403 || e.code === 4410;
        this.onrefused(e.reason || 'internal');
        return;
      }
      this.retry();
    };
  }
  private retry() {
    if (this.closed) return;
    clearTimeout(this.again);
    this.again = setTimeout(
      () => {
        this.again = undefined;
        if (!this.closed) this.connect();
      },
      Math.min(8000, 400 * 2 ** this.tries++),
    );
  }
  /**
   * The connection is unresponsive (network switch, sleep, host gone). The browser may take minutes
   * to notice, so give up the old one here and reconnect.
   */
  private lost() {
    const old = this.ws;
    this.ws = null;
    clearInterval(this.ping);
    clearTimeout(this.probing);
    this.probing = undefined;
    old?.close();
    this.onstatus(false);
    this.retry();
  }
  /**
   * Network restored or screen shown again: reconnect at once if waiting, and verify a connection
   * that only seems alive.
   */
  private wake = () => {
    if (this.closed) return;
    if (this.again !== undefined) {
      this.tries = 0;
      this.connect();
      return;
    }
    if (this.ws?.readyState !== WebSocket.OPEN || this.probing !== undefined) return;
    this.sync();
    this.probing = setTimeout(() => {
      this.probing = undefined;
      this.lost();
    }, PROBE_MS);
  };
  private watch() {
    if (this.watching || typeof addEventListener === 'undefined') return;
    this.watching = true;
    addEventListener('online', this.wake);
    addEventListener('pageshow', (e) => {
      if ((e as PageTransitionEvent).persisted) this.wake();
    });
    if (typeof document !== 'undefined')
      document.addEventListener('visibilitychange', () => {
        if (!document.hidden) this.wake();
      });
  }
  reconnect(h: Partial<Socket['hello']>) {
    Object.assign(this.hello, h);
    if (this.barred && !('room' in h)) return;
    this.barred = false;
    const old = this.ws;
    this.ws = null;
    old?.close();
    this.connect();
  }
  /**
   * Leaving the room yourself: actions such as changing identity do not reconnect; only reconnect
   * with a room does.
   */
  bar() {
    this.barred = true;
  }
  close() {
    this.closed = true;
    clearTimeout(this.again);
    this.again = undefined;
    this.ws?.close();
  }
  /**
   * This person is gone (signed out or switched accounts): end the connection at once, leave no
   * unsent actions, and use a new reconnect code afterwards. Call reconnect to connect again.
   */
  end() {
    const old = this.ws;
    this.ws = null;
    this.closed = true;
    clearInterval(this.ping);
    clearTimeout(this.again);
    this.again = undefined;
    clearTimeout(this.probing);
    this.probing = undefined;
    this.outbox.length = 0;
    this.hello.name = null;
    CLIENT = make();
    old?.close();
    this.onstatus(false);
  }
  private sync() {
    this.missed++;
    this.send({ type: 'ping', t: performance.timeOrigin + performance.now() });
  }
  private clock(t: number, server: number) {
    const now = performance.timeOrigin + performance.now(),
      rtt = now - t,
      offset = server + rtt / 2 - now;
    // The error ranges of the two measurements do not overlap: the clock drifted during sleep, so
    // measure again
    if (this.samples.some((s) => Math.abs(s.offset - offset) > (s.rtt + rtt) / 2 + 100))
      this.samples = [];
    this.samples.push({ rtt, offset });
    if (this.samples.length > 12) this.samples.shift();
    const best = this.samples.reduce((a, b) => (b.rtt < a.rtt ? b : a));
    this.offset = best.offset;
    this.rtt = best.rtt;
  }
  now() {
    return performance.timeOrigin + performance.now() + this.offset;
  }
  /** While disconnected, only KEPT messages are held to be sent once connected. */
  send(m: ClientMessage) {
    if (this.ws?.readyState === WebSocket.OPEN) this.ws.send(JSON.stringify(m));
    else if (KEPT.has(m.type)) this.outbox.push(m);
    else if (!QUIET.has(m.type)) this.onblocked(m);
  }
  on<T extends ServerMessage['type']>(type: T, fn: (m: Msg<T>) => void) {
    let s = this.handlers.get(type);
    if (!s) this.handlers.set(type, (s = new Set()));
    s.add(fn as never);
    return () => {
      s.delete(fn as never);
    };
  }
}
export const socket = new Socket();
