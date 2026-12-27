import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Room } from '@/lib/api/types';
import type { Update } from './updates.svelte';
const host = vi.hoisted(() => {
  const update = { state: vi.fn(), check: vi.fn(), install: vi.fn(), page: vi.fn() },
    desktop = { window: 'main', set: vi.fn(), update };
  (globalThis as { karaDesktop?: unknown }).karaDesktop = desktop;
  return desktop;
});
vi.mock('./session.svelte', () => ({ session: { isOwner: true } }));
vi.mock('./room.svelte', () => ({
  room: {
    room: null,
    refused: null,
    get queue() {
      return (this as unknown as { room: Room | null }).room?.queue ?? [];
    },
    get current() {
      return (this as unknown as { room: Room | null }).room?.current ?? null;
    },
  },
}));
vi.mock('./toast.svelte', () => ({ toast: vi.fn() }));

const base = { auto: true, can_install: true },
  found: Update = { ...base, state: 'available', version: '0.2.2' };
const make = (phase: Room['phase'] = 'idle', queue: string[] = []) =>
  ({ phase, current: null, queue: queue.map((id) => ({ id })) }) as unknown as Room;
const storage = () => {
  const m = new Map<string, string>();
  return {
    getItem: (k: string) => m.get(k) ?? null,
    setItem: (k: string, v: string) => void m.set(k, v),
  };
};
let now: Update,
  dialog: object | null,
  path: string,
  on: Map<string, () => void>,
  off: (() => void) | undefined;
/** Reload the module, which amounts to reopening the page. */
async function start() {
  off?.();
  vi.resetModules();
  const { updates } = await import('./updates.svelte'),
    { room } = await import('./room.svelte'),
    { session } = await import('./session.svelte'),
    { toast } = await import('./toast.svelte');
  const r = room as unknown as { room: Room | null; refused: string | null };
  r.room = make();
  (session as { isOwner: boolean }).isOwner = true;
  vi.mocked(toast).mockClear();
  off = updates.watch(() => path);
  return { updates, room: r, session: session as { isOwner: boolean }, toast };
}
const pass = (ms: number) => vi.advanceTimersByTimeAsync(ms);
beforeEach(() => {
  vi.useFakeTimers();
  now = { ...base, state: 'unknown' };
  dialog = null;
  path = '/';
  on = new Map();
  host.window = 'main';
  host.update.state.mockReset().mockImplementation(async () => now);
  host.update.check.mockReset().mockImplementation(async () => now);
  host.update.install.mockReset().mockResolvedValue(undefined);
  vi.stubGlobal('localStorage', storage());
  vi.stubGlobal('sessionStorage', storage());
  vi.stubGlobal('document', { querySelector: () => dialog });
  vi.stubGlobal('addEventListener', (e: string, f: () => void) => on.set(e, f));
  vi.stubGlobal('removeEventListener', () => {});
});
afterEach(() => {
  off?.();
  off = undefined;
  vi.clearAllTimers();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('asking to update', () => {
  it('asks a few seconds after the check finishes', async () => {
    const { updates } = await start();
    await pass(3000);
    expect(updates.open).toBe(false);
    now = found;
    await pass(3000);
    expect(updates.open).toBe(true);
    expect(updates.version).toBe('0.2.2');
  });
  it('stops reading often when nothing is ever checked', async () => {
    await start();
    await pass(120_000);
    const n = host.update.state.mock.calls.length;
    expect(n).toBe(21);
    await pass(120_000);
    expect(host.update.state.mock.calls.length).toBe(n);
  });
  it('does not read often when checking is switched off', async () => {
    now = { ...base, auto: false, state: 'unknown' };
    await start();
    await pass(60_000);
    expect(host.update.state).toHaveBeenCalledTimes(1);
  });
  it('stays quiet when there is nothing new or the check failed', async () => {
    for (const s of [
      { ...base, state: 'latest' },
      { ...base, state: 'failed', offline: true },
    ] as Update[]) {
      now = s;
      const { updates } = await start();
      await pass(5000);
      expect(updates.open).toBe(false);
    }
  });
  it('is only for the owner in the main window', async () => {
    now = found;
    const a = await start();
    a.session.isOwner = false;
    await pass(5000);
    expect(a.updates.open).toBe(false);
    host.window = 'stage';
    host.update.state.mockClear();
    const b = await start();
    await pass(5000);
    expect(b.updates.open).toBe(false);
    expect(host.update.state).not.toHaveBeenCalled();
  });
  it('waits until the next start after "later"', async () => {
    now = found;
    const a = await start();
    await pass(1000);
    a.updates.later();
    await pass(5000);
    expect(a.updates.open).toBe(false);
    const reload = await start();
    await pass(5000);
    expect(reload.updates.open).toBe(false);
    vi.stubGlobal('sessionStorage', storage());
    const next = await start();
    await pass(1000);
    expect(next.updates.open).toBe(true);
  });
  it('skips one version only and still shows it in settings', async () => {
    now = found;
    const a = await start();
    await pass(1000);
    a.updates.skip();
    expect(a.updates.open).toBe(false);
    vi.stubGlobal('sessionStorage', storage());
    const b = await start();
    await pass(5000);
    expect(b.updates.open).toBe(false);
    expect(b.updates.waiting).toBe('0.2.2');
    now = { ...found, version: '0.2.3' };
    const c = await start();
    await pass(1000);
    expect(c.updates.open).toBe(true);
  });
  it('works without storage', async () => {
    const bad = {
      getItem: () => {
        throw new Error();
      },
      setItem: () => {
        throw new Error();
      },
    };
    vi.stubGlobal('localStorage', bad);
    vi.stubGlobal('sessionStorage', bad);
    now = found;
    const { updates } = await start();
    await pass(1000);
    expect(updates.open).toBe(true);
    updates.skip();
    await pass(5000);
    expect(updates.open).toBe(false);
  });
  it('does not take a tap meant for something else as an answer', async () => {
    now = found;
    const { updates } = await start();
    await pass(400);
    expect(updates.open).toBe(true);
    updates.later();
    await pass(1000);
    expect(updates.open).toBe(true);
  });
});
describe('not getting in the way', () => {
  it.each(['/stage', '/setup', '/songs/x/edit', '/songs/x/lyrics', '/settings/about'])(
    'waits on %s',
    async (p) => {
      now = found;
      path = p;
      const { updates } = await start();
      await pass(5000);
      expect(updates.open).toBe(false);
      path = '/';
      await pass(500);
      expect(updates.open).toBe(true);
    },
  );
  it.each(['ready', 'singing'] as const)('waits while a song is %s', async (phase) => {
    now = found;
    const { updates, room } = await start();
    room.room = make(phase);
    await pass(5000);
    expect(updates.open).toBe(false);
    room.room = make();
    await pass(500);
    expect(updates.open).toBe(true);
  });
  it('waits until the room is known', async () => {
    now = found;
    const { updates, room } = await start();
    room.room = null;
    await pass(5000);
    expect(updates.open).toBe(false);
    room.refused = 'left';
    await pass(500);
    expect(updates.open).toBe(true);
    room.refused = null;
  });
  it('waits for other dialogs and for typing', async () => {
    now = found;
    dialog = {};
    const { updates } = await start();
    await pass(5000);
    expect(updates.open).toBe(false);
    on.get('input')!();
    dialog = null;
    await pass(2000);
    expect(updates.open).toBe(false);
    await pass(1000);
    expect(updates.open).toBe(true);
  });
  it('closes when someone adds a song and asks again afterwards', async () => {
    now = found;
    const { updates, room } = await start();
    await pass(1000);
    room.room = make('idle', ['a']);
    await pass(5000);
    expect(updates.open).toBe(false);
    room.room = make();
    await pass(1000);
    expect(updates.open).toBe(true);
  });
  it('does not ask again about a version found by hand', async () => {
    path = '/settings/about';
    const { updates } = await start();
    now = found;
    await updates.check();
    path = '/';
    await pass(5000);
    expect(updates.open).toBe(false);
  });
});
describe('installing', () => {
  it('follows the download, then offers another try', async () => {
    now = found;
    const { updates, toast } = await start();
    await pass(1000);
    let end = () => {};
    host.update.install.mockImplementation(
      () =>
        new Promise<void>((r) => {
          end = r;
        }),
    );
    const p = updates.install();
    void updates.install();
    now = { ...base, state: 'downloading', version: '0.2.2', done: 1, total: 2 };
    await pass(600);
    expect(updates.now?.state).toBe('downloading');
    expect(host.update.install).toHaveBeenCalledTimes(1);
    now = { ...base, state: 'failed', offline: true };
    end();
    await p;
    expect(updates.open).toBe(true);
    expect(updates.version).toBe('0.2.2');
    expect(updates.running).toBe(false);
    expect(toast).not.toHaveBeenCalled();
  });
  it('says why it did not start', async () => {
    now = found;
    const { updates, toast } = await start();
    await pass(1000);
    host.update.install.mockRejectedValue('busy');
    await updates.install();
    expect(updates.refused).toBe('busy');
    expect(updates.open).toBe(true);
    expect(toast).not.toHaveBeenCalled();
  });
  it('tells the owner about a failure after the dialog was closed', async () => {
    now = found;
    const { updates, toast } = await start();
    await pass(1000);
    let end = () => {};
    host.update.install.mockImplementation(
      () =>
        new Promise<void>((r) => {
          end = r;
        }),
    );
    const p = updates.install();
    updates.later();
    now = { ...base, state: 'failed', offline: false };
    end();
    await p;
    expect(toast).toHaveBeenCalledTimes(1);
  });
});
