import { BASE, getToken } from '../api/client';
import type { ClientKind, ClientMessage, ServerMessage } from '../api/types';

type Msg<T extends ServerMessage['type']> = Extract<ServerMessage, { type: T }>;
const CLIENT_KEY = 'kara_client',
  make = () =>
    Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) =>
      b.toString(16).padStart(2, '0'),
    ).join('');
/** 每個分頁一個重連碼，重新整理或登入後保留同一個 member_id，登出後換新。離開頁面時才寫回，複製分頁不會拿到同一個碼。 */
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
        /* 略 */
      }
    });
  } catch {
    /* 私密瀏覽 */
  }
  return id || make();
})();
/** 不該自動重連的關閉代碼：拒絕加入、登入失效、被請離、房間關閉。 */
const REFUSED = new Set([4400, 4401, 4403, 4410]);
/** 斷線期間先留著、連上後補送的訊息：點歌、成績與這台裝置自己的設定。其他操作（播放、切歌、改清單）過了時機就不對，直接放棄。 */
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
/** 本來就一直在送，漏掉不用說明。 */
const QUIET = new Set<ClientMessage['type']>(['ping', 'position', 'pitch', 'live', 'reaction']);
const PING_MS = 4000,
  /** 連續幾次沒有回音就算斷線（8 到 12 秒） */ MISSED = 2,
  /** 剛醒來或換了網路時，等這麼久確認連線 */ PROBE_MS = 3000,
  OPEN_MS = 10_000;
/** 自動重連的 WebSocket，並估算伺服器時差。 */
export class Socket {
  private ws: WebSocket | null = null;
  private handlers = new Map<string, Set<(m: never) => void>>();
  private outbox: ClientMessage[] = [];
  private tries = 0;
  private closed = false;
  /** 被請離、房間已關閉或自己離開：只有明確加入房間才會再連線 */ private barred = false;
  private ping?: ReturnType<typeof setInterval>;
  private again?: ReturnType<typeof setTimeout>;
  private probing?: ReturnType<typeof setTimeout>;
  /** 送出後還沒有回音的次數。用次數而不是時間，裝置睡眠或分頁在背景時不會誤判 */ private missed = 0;
  private watching = false;
  private samples: { rtt: number; offset: number }[] = [];
  offset = 0;
  rtt = 0;
  onstatus: (up: boolean) => void = () => {};
  /** 伺服器拒絕加入或要求離開（房間不存在、沒有權限、登入失效、被請離、房間關閉）。不會自動重試。被請離與房間關閉後，要指定 room 的 reconnect 才會再連線。 */
  onrefused: (code: string) => void = () => {};
  /** 斷線期間的操作沒有送出，也不會補送。 */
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
      this.samples = []; // 睡眠後時鐘可能已經偏移，舊的量測不能用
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
      if (this.ws !== ws) return; // 已經換了房間或身分，舊連線的訊息不再採用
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
  /** 連線已經沒有反應（換網路、睡眠、主機消失）。瀏覽器可能要好幾分鐘才發現，所以自己放棄舊的再連。 */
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
  /** 網路恢復或畫面重新顯示：等待重連的馬上連，看似連著的確認一次。 */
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
  /** 自己離開房間：換身分之類的動作不會重新連線，要指定 room 的 reconnect 才會。 */
  bar() {
    this.barred = true;
  }
  close() {
    this.closed = true;
    clearTimeout(this.again);
    this.again = undefined;
    this.ws?.close();
  }
  /** 這個人離開了（登出或換帳號）：立刻結束連線，不留下未送出的操作，之後用新的重連碼。再次連線要呼叫 reconnect。 */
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
    // 兩次量測的誤差範圍沒有交集：時鐘在睡眠期間偏移了，重新量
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
  /** 斷線時只有 KEPT 的訊息會留到連上再送。 */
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
