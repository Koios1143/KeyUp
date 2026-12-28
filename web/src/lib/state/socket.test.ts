import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { FakeWs, fakeBrowser, fakeRoom, welcome } from './testing/ws';

const song = (id: string) => ({ id, title: id.toUpperCase() }) as never,
  item = (id: string, s: string) => ({ id, song: { id: s, title: s } }) as never;
describe('connection', () => {
  let room: (typeof import('./room.svelte'))['room'],
    socket: (typeof import('./socket'))['socket'],
    toasts: (typeof import('./toast.svelte'))['toasts'],
    web: ReturnType<typeof fakeBrowser>;
  beforeEach(async () => {
    vi.useFakeTimers();
    vi.resetModules();
    web = fakeBrowser();
    ({ room } = await import('./room.svelte'));
    ({ socket } = await import('./socket'));
    ({ toasts } = await import('./toast.svelte'));
    room.start();
    FakeWs.last.open();
    FakeWs.last.get(welcome());
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });
  const texts = () => toasts.items.map((x) => x.text),
    answer = () =>
      FakeWs.last.get({
        type: 'pong',
        t: performance.timeOrigin + performance.now(),
        server_time: Date.now(),
      });

  it('reconnects when nothing answers for twelve seconds', () => {
    const a = FakeWs.last;
    vi.advanceTimersByTime(11_000);
    expect(room.online).toBe(true);
    vi.advanceTimersByTime(1500);
    expect(room.online).toBe(false);
    expect(a.readyState).toBe(3);
    vi.advanceTimersByTime(1000);
    expect(FakeWs.last).not.toBe(a);
    expect(FakeWs.last.client).toBe(a.client);
    FakeWs.last.open();
    expect(room.online).toBe(true);
    a.onclose!({ code: 1006, reason: '' });
    expect(room.online).toBe(true);
    expect(FakeWs.all.length).toBe(2);
  });
  it('stays connected while the server answers', () => {
    for (let i = 0; i < 40; i++) {
      vi.advanceTimersByTime(4000);
      answer();
    }
    expect(FakeWs.all.length).toBe(1);
    vi.setSystemTime(Date.now() + 3_600_000);
    vi.advanceTimersByTime(5000);
    expect(room.online).toBe(true); // The first timer tick after sleeping for an hour
  });
  it('gives up on a connection that never opens', () => {
    FakeWs.last.drop();
    vi.advanceTimersByTime(400);
    const b = FakeWs.last;
    vi.advanceTimersByTime(10_800);
    expect(b.readyState).toBe(3);
    expect(FakeWs.last).not.toBe(b);
  });
  it('checks at once when the page returns or the network is back', () => {
    web.fire('visibilitychange');
    vi.advanceTimersByTime(1000);
    answer();
    vi.advanceTimersByTime(2500);
    expect(FakeWs.all.length).toBe(1);
    web.fire('online');
    vi.advanceTimersByTime(3000);
    expect(room.online).toBe(false);
    web.fire('online');
    expect(FakeWs.all.length).toBe(2);
    FakeWs.last.drop();
    const n = FakeWs.all.length;
    web.document.hidden = true;
    web.fire('visibilitychange');
    expect(FakeWs.all.length).toBe(n);
    web.document.hidden = false;
    web.fire('visibilitychange');
    expect(FakeWs.all.length).toBe(n + 1);
  });
  it('does not come back after being removed', () => {
    FakeWs.last.drop(4403, 'removed_from_room');
    web.fire('online');
    web.fire('visibilitychange');
    vi.advanceTimersByTime(60_000);
    expect(FakeWs.all.length).toBe(1);
  });
  it('says the host switched the remote off, stays out, and can be tried again', () => {
    const e = { type: 'error', error: { code: 'feature_disabled', message: '', retryable: false } };
    FakeWs.last.get(e);
    FakeWs.last.drop(4400, 'feature_disabled');
    vi.advanceTimersByTime(400);
    expect(room.refused).toBe('feature_disabled');
    expect(room.room).toBeNull();
    expect(texts()).toEqual(['主機已關閉手機遙控']);
    vi.advanceTimersByTime(60_000);
    expect(FakeWs.all.length).toBe(1);
    room.enqueue(song('a'));
    expect(texts().at(-1)).toBe('主機已關閉手機遙控');
    room.rejoin();
    FakeWs.last.open();
    FakeWs.last.get(welcome());
    expect(room.refused).toBeNull();
    expect(room.room).not.toBeNull();
  });
  it('still explains a refused action that does not end the connection', () => {
    FakeWs.last.get({
      type: 'error',
      error: { code: 'feature_disabled', message: '', retryable: false },
    });
    vi.advanceTimersByTime(300);
    expect(texts()).toEqual(['這項功能已停用。可以在設定中開啟。']);
  });
  it('drops transport commands while offline, says so once, and keeps songs and results', () => {
    FakeWs.last.drop();
    for (let i = 0; i < 3; i++) room.send({ type: 'skip' });
    room.send({ type: 'seek', position_ms: 1 });
    room.send({ type: 'clear_queue' });
    room.send({ type: 'finished', result: [] });
    room.enqueue(song('a'));
    expect(texts()).toEqual(['連線中斷，這次操作沒有送出。', '連線中斷，恢復後會加入「A」。']);
    vi.advanceTimersByTime(400);
    FakeWs.last.open();
    expect(FakeWs.last.types()).toEqual(['hello', 'finished', 'enqueue', 'ping']);
  });
  it('measures the clock again after reconnecting, or when it moved', () => {
    vi.useRealTimers();
    let clock = 1000;
    vi.stubGlobal('performance', { timeOrigin: 0, now: () => clock });
    for (const reconnect of [true, false]) {
      FakeWs.last.get({ type: 'pong', t: clock - 4, server_time: clock });
      if (reconnect) {
        socket.reconnect({});
        FakeWs.last.open();
      }
      clock += 60;
      FakeWs.last.get({ type: 'pong', t: clock - 50, server_time: clock + 300_000 });
      expect(socket.offset).toBeCloseTo(300_025, 0);
    }
    socket.close();
  });
  it('says a song was added only when it is in the queue', () => {
    room.enqueue(song('a'));
    expect(texts()).toEqual([]);
    FakeWs.last.get({ type: 'room_state', room: fakeRoom({ queue: [item('q1', 'b')] }) });
    expect(texts()).toEqual([]);
    FakeWs.last.get({
      type: 'room_state',
      room: fakeRoom({ queue: [item('q1', 'b'), item('q2', 'a')] }),
    });
    expect(texts()).toEqual(['已點「A」，第 2 首']);
    room.enqueue(song('a'), { next: true });
    FakeWs.last.get({ type: 'room_state', room: fakeRoom({ current: item('q3', 'a') }) });
    expect(texts()).toEqual(['已點「A」，第 2 首', '「A」即將開始']);
  });
  it('shows only the reason when the server refuses a song', () => {
    room.enqueue(song('a'));
    FakeWs.last.get({ type: 'error', error: { code: 'forbidden', message: '', retryable: false } });
    expect(texts()).toHaveLength(1);
    expect(toasts.items[0].kind).toBe('bad');
    FakeWs.last.get({ type: 'room_state', room: fakeRoom({ queue: [item('q9', 'a')] }) });
    expect(texts()).toHaveLength(1);
  });
});
