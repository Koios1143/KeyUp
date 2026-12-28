import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { FakeWs, fakeBrowser, welcome } from './testing/ws';

const net = vi.hoisted(() => ({ info: vi.fn() }));
vi.mock('../api', async (real) => ({
  ...(await real<object>()),
  api: { info: net.info, me: () => Promise.reject(new Error('nobody')) },
}));
const info = (scoring: boolean) => ({ features: { scoring }, urls: [] });

describe('server info', () => {
  let session: (typeof import('./session.svelte'))['session'],
    room: (typeof import('./room.svelte'))['room'];
  const changed = () => FakeWs.last.get({ type: 'info_changed' }),
    scoring = () => session.info?.features.scoring,
    wait = () => vi.advanceTimersByTimeAsync(3000);
  beforeEach(async () => {
    vi.useFakeTimers();
    vi.resetModules();
    fakeBrowser();
    net.info.mockReset().mockResolvedValue(info(true));
    ({ session } = await import('./session.svelte'));
    ({ room } = await import('./room.svelte'));
    await session.load();
    room.start();
    FakeWs.last.open();
    FakeWs.last.get(welcome());
    await wait();
    net.info.mockClear();
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it('is read again once, within three seconds, after several messages', async () => {
    net.info.mockResolvedValue(info(false));
    changed();
    changed();
    expect(net.info).not.toHaveBeenCalled();
    expect(scoring()).toBe(true);
    await wait();
    expect(net.info).toHaveBeenCalledTimes(1);
    expect(scoring()).toBe(false);
    changed();
    await wait();
    expect(net.info).toHaveBeenCalledTimes(2);
  });
  it('does not make every page ask at the same moment', async () => {
    const r = vi.spyOn(Math, 'random').mockReturnValue(0.9);
    changed();
    await vi.advanceTimersByTimeAsync(2600);
    expect(net.info).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(200);
    expect(net.info).toHaveBeenCalledTimes(1);
    r.mockRestore();
  });
  it('is read again after a reconnect', async () => {
    FakeWs.last.drop();
    net.info.mockResolvedValue(info(false));
    await vi.advanceTimersByTimeAsync(400);
    FakeWs.last.open();
    FakeWs.last.get(welcome());
    await wait();
    expect(scoring()).toBe(false);
  });
  it('keeps what it has when the server does not answer', async () => {
    net.info.mockRejectedValue(new Error('offline'));
    changed();
    await wait();
    expect(scoring()).toBe(true);
  });
  it('ignores an old answer that arrives late', async () => {
    let late!: (x: unknown) => void;
    net.info
      .mockReturnValueOnce(
        new Promise((r) => {
          late = r;
        }),
      )
      .mockResolvedValue(info(false));
    const a = session.reload();
    await session.reload();
    late(info(true));
    await a;
    expect(scoring()).toBe(false);
  });
  it('leaves the object alone when nothing changed', async () => {
    const before = session.info;
    await session.reload();
    expect(session.info).toBe(before);
  });
});
