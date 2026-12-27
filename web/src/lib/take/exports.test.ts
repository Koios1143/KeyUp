import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Result } from './export';
import { Exports, type Kit } from './exports.svelte';

const tick = async () => {
  for (let i = 0; i < 10; i++) await Promise.resolve();
};
/** A job whose completion the test controls. */
function job() {
  let ok!: () => void,
    no!: (e: unknown) => void,
    kit: Kit | null = null;
  const dispose = vi.fn(),
    done = new Promise<void>((a, b) => {
      ok = a;
      no = b;
    }),
    work = async (k: Kit): Promise<Result> => {
      kit = k;
      await Promise.race([
        done,
        new Promise((_, x) =>
          k.signal.addEventListener('abort', () => x(new DOMException('x', 'AbortError'))),
        ),
      ]);
      return {
        file: new Blob(['x']) as File,
        seconds: 1,
        frames: 1,
        speed: 1,
        noVideo: false,
        dispose,
      };
    };
  return {
    work,
    ok: () => ok(),
    no: (e: unknown) => no(e),
    dispose,
    get kit() {
      return kit;
    },
  };
}
const about = { take: 't', title: 'x', sound: false },
  states = (q: Exports) => q.items.map((x) => x.state);
beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

describe('exports', () => {
  it('are made one after another', async () => {
    const q = new Exports(),
      a = job(),
      b = job();
    q.add(about, a.work);
    q.add(about, b.work);
    expect(states(q)).toEqual(['run', 'wait']);
    expect(b.kit).toBeNull();
    expect(q.active).toBe(true);
    a.ok();
    await tick();
    expect(states(q)).toEqual(['done', 'run']);
    expect(q.items[0].url).toMatch(/^blob:/);
    b.ok();
    await tick();
    expect(states(q)).toEqual(['done', 'done']);
    expect(q.active).toBe(false);
  });
  it('can be cancelled while running or waiting', async () => {
    const q = new Exports(),
      a = job(),
      b = job(),
      c = job(),
      x = q.add(about, a.work),
      y = q.add(about, b.work);
    q.add(about, c.work);
    q.remove(y);
    q.remove(x);
    expect(a.kit!.signal.aborted).toBe(true);
    await tick();
    expect(states(q)).toEqual(['run']);
    expect(b.kit).toBeNull();
    expect(c.kit).not.toBeNull();
  });
  it('say why they failed, let the next one begin, and can be tried again', async () => {
    const q = new Exports(),
      a = job(),
      b = job(),
      x = q.add(about, a.work);
    q.add(about, b.work);
    a.no(Object.assign(new Error('space'), { code: 'space' }));
    await tick();
    expect(states(q)).toEqual(['failed', 'run']);
    expect(q.items[0].error).toBeTruthy();
    q.retry(x);
    expect(states(q)).toEqual(['run', 'wait']);
    const first = a.kit;
    b.ok();
    await tick();
    expect(a.kit).not.toBe(first);
    expect(states(q)[0]).toBe('done');
  });
  it('wait while somebody sings and go on afterwards', async () => {
    const q = new Exports(),
      a = job(),
      b = job();
    q.add(about, a.work);
    expect(a.kit!.wait()).toBeNull();
    q.pause(true);
    let passed = false;
    void a.kit!.wait()!.then(() => {
      passed = true;
    });
    await tick();
    vi.advanceTimersByTime(60_000);
    await tick();
    expect(passed).toBe(false);
    let slow = false;
    void a.kit!.wait(6000)!.then(() => {
      slow = true;
    });
    vi.advanceTimersByTime(6000);
    await tick();
    expect(slow).toBe(true);
    a.ok();
    await tick();
    q.add(about, b.work);
    expect(states(q)).toEqual(['done', 'wait']);
    q.pause(false);
    await tick();
    expect(passed).toBe(true);
    expect(states(q)).toEqual(['done', 'run']);
  });
  it('stop waiting when they are cancelled', async () => {
    const q = new Exports(),
      a = job(),
      id = q.add(about, a.work);
    q.pause(true);
    let passed = false;
    void a.kit!.wait()!.then(() => {
      passed = true;
    });
    q.remove(id);
    await tick();
    expect(passed).toBe(true);
  });
  it('keep the file a little longer than the row', async () => {
    const q = new Exports(),
      a = job(),
      id = q.add(about, a.work);
    a.ok();
    await tick();
    q.remove(id);
    expect(q.items).toEqual([]);
    expect(a.dispose).not.toHaveBeenCalled();
    vi.advanceTimersByTime(60_000);
    expect(a.dispose).toHaveBeenCalledOnce();
  });
});
