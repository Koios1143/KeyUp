import { vi } from 'vitest';
import type { ClientMessage, Room, ServerMessage } from '../../api/types';

/** 測試用的 WebSocket：由測試決定何時連上、收到什麼、何時斷線。 */
export class FakeWs {
  static OPEN = 1;
  static all: FakeWs[] = [];
  static get last() {
    return FakeWs.all.at(-1)!;
  }
  readyState = 0;
  sent: ClientMessage[] = [];
  client: string;
  onopen?: () => void;
  onmessage?: (e: { data: string }) => void;
  onclose?: (e: { code: number; reason: string }) => void;
  constructor(url: URL) {
    this.client = url.searchParams.get('client')!;
    FakeWs.all.push(this);
  }
  open() {
    this.readyState = 1;
    this.onopen!();
  }
  send(x: string) {
    this.sent.push(JSON.parse(x));
  }
  /** 頁面自己關閉。瀏覽器晚一點才通知 onclose，這裡不通知。 */
  close() {
    this.readyState = 3;
  }
  /** 伺服器或網路關閉連線。 */
  drop(code = 1006, reason = '') {
    this.readyState = 3;
    this.onclose!({ code, reason });
  }
  get(m: ServerMessage | { type: string; [k: string]: unknown }) {
    this.onmessage!({ data: JSON.stringify(m) });
  }
  types() {
    return this.sent.map((x) => x.type);
  }
}
export const fakeRoom = (x: Partial<Room> = {}) =>
  ({
    code: '1',
    is_local: true,
    members: [{ id: 'm1', kind: 'remote', connected: true }],
    queue: [],
    current: null,
    ...x,
  }) as unknown as Room;
export const welcome = (r: Room = fakeRoom()) => ({ type: 'welcome', member_id: 'm1', room: r });
export function fakeStorage() {
  const m = new Map<string, string>();
  return {
    getItem: (k: string) => m.get(k) ?? null,
    setItem: (k: string, v: string) => void m.set(k, v),
    removeItem: (k: string) => void m.delete(k),
  };
}
/** 換上假的瀏覽器環境。呼叫後再動態載入要測的模組。全域事件用 fire 觸發。 */
export function fakeBrowser(path = '/') {
  FakeWs.all = [];
  const on = new Map<string, (() => void)[]>(),
    add = (t: string, f: () => void) => void on.set(t, [...(on.get(t) ?? []), f]),
    document = { hidden: false, addEventListener: add, removeEventListener() {} };
  vi.stubGlobal('localStorage', fakeStorage());
  vi.stubGlobal('location', { href: `http://x.test${path}`, pathname: path });
  vi.stubGlobal('WebSocket', FakeWs);
  vi.stubGlobal('addEventListener', add);
  vi.stubGlobal('document', document);
  return {
    document,
    fire: (t: string) => {
      for (const f of on.get(t) ?? []) f();
    },
  };
}
