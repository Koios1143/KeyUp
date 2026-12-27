/**
 * Files being exported and just finished. Work continues after leaving the export screen; one at a
 * time, the rest queued. The encoding code is not loaded here because every page uses this module.
 */
import { ApiFail } from '@/lib/api/client';
import { errorText } from '@/lib/api/error';
import { t } from '@/lib/i18n';
import type { ExportFail, FailCode, Progress, Result } from './export';
import { held, hold } from './files';

export type Kit = {
  signal: AbortSignal;
  onprogress: (p: Progress) => void;
  wait: (ms?: number) => Promise<void> | null;
};
export type Work = (o: Kit) => Promise<Result>;
export type Item = {
  id: number;
  /** Which performance */
  take: string;
  title: string;
  sound: boolean;
  state: 'wait' | 'run' | 'done' | 'failed';
  progress: Progress | null;
  result: Result | null;
  url: string;
  error: string | null;
};
/** The download may still be in progress, so delete the file a bit later. */
const LATER = 60_000;
/**
 * `ExportFail` cannot be imported here, so check the type of the code; the browser's own error
 * codes are numbers.
 */
const why = (e: unknown) => {
  const code = (e as ExportFail | null)?.code as FailCode | undefined;
  return typeof code === 'string' && !(e instanceof ApiFail)
    ? t(`take.fail.${code}`)
    : errorText(e);
};

export class Exports {
  items = $state.raw<Item[]>([]);
  /** Someone is singing, so yield performance first */
  paused = $state(false);
  private works = new Map<number, Work>();
  private stop: { id: number; at: AbortController } | null = null;
  private waiting = new Set<() => void>();
  private n = 0;
  get active() {
    return this.items.some((x) => x.state === 'run' || x.state === 'wait');
  }
  private set(id: number, x: Partial<Item>) {
    this.items = this.items.map((i) => (i.id === id ? { ...i, ...x } : i));
  }
  add(o: Pick<Item, 'take' | 'title' | 'sound'>, work: Work): number {
    const id = ++this.n;
    this.works.set(id, work);
    this.items = [
      ...this.items,
      { ...o, id, state: 'wait', progress: null, result: null, url: '', error: null },
    ];
    this.next();
    return id;
  }
  /** Try again after a failure, at the end of the queue. */
  retry(id: number) {
    const i = this.items.find((x) => x.id === id);
    if (i?.state !== 'failed') return;
    this.items = [
      ...this.items.filter((x) => x !== i),
      { ...i, state: 'wait', error: null, progress: null },
    ];
    this.next();
  }
  /** Cancel one that is running or queued, or dismiss a finished one. */
  remove(id: number) {
    const i = this.items.find((x) => x.id === id);
    if (!i) return;
    this.items = this.items.filter((x) => x !== i);
    this.works.delete(id);
    if (this.stop?.id === id) this.stop.at.abort();
    const { result, url } = i;
    if (result)
      setTimeout(() => {
        URL.revokeObjectURL(url);
        result.dispose();
      }, LATER);
  }
  pause(on: boolean) {
    if (on === this.paused) return;
    this.paused = on;
    if (!on) {
      for (const f of [...this.waiting]) f();
      this.next();
    }
  }
  private wait(signal: AbortSignal, ms?: number): Promise<void> | null {
    if (!this.paused || signal.aborted) return null;
    return new Promise((ok) => {
      let id: ReturnType<typeof setTimeout> | undefined;
      const go = () => {
        clearTimeout(id);
        this.waiting.delete(go);
        signal.removeEventListener('abort', go);
        ok();
      };
      this.waiting.add(go);
      signal.addEventListener('abort', go);
      if (ms) id = setTimeout(go, ms);
    });
  }
  private next() {
    if (this.stop || this.paused) return;
    const i = this.items.find((x) => x.state === 'wait'),
      work = i && this.works.get(i.id);
    if (i && work) void this.run(i.id, work);
  }
  private async run(id: number, work: Work) {
    const at = new AbortController(),
      { signal } = at;
    this.stop = { id, at };
    this.set(id, { state: 'run', progress: { stage: 'mix', ratio: 0, left: null } });
    try {
      const result = await work({
        signal,
        onprogress: (progress) => {
          if (!signal.aborted) this.set(id, { progress });
        },
        wait: (ms) => this.wait(signal, ms),
      });
      if (signal.aborted) {
        result.dispose();
        return;
      }
      this.works.delete(id);
      this.set(id, {
        state: 'done',
        progress: null,
        result,
        url: URL.createObjectURL(result.file),
      });
    } catch (e) {
      if (!signal.aborted) this.set(id, { state: 'failed', progress: null, error: why(e) });
    } finally {
      this.stop = null;
      this.next();
    }
  }
}
export const exports = new Exports();

const SINGING = 'keyup-singing';
/**
 * Call once in App. `singing` means the stage in this tab is playing; other tabs of the same
 * browser also yield performance.
 */
export function watchExports(singing: () => boolean) {
  $effect(() => {
    if (singing()) return hold(SINGING);
  });
  $effect(() => {
    if (!exports.active) {
      exports.pause(false);
      return;
    }
    if (singing()) {
      exports.pause(true);
      return;
    }
    let on = true;
    const look = async () => {
      const x = await held(SINGING);
      if (on) exports.pause(x);
    };
    void look();
    const id = setInterval(look, 700);
    return () => {
      on = false;
      clearInterval(id);
    };
  });
  $effect(() => {
    if (!exports.active) return;
    const f = (e: BeforeUnloadEvent) => e.preventDefault();
    addEventListener('beforeunload', f);
    return () => removeEventListener('beforeunload', f);
  });
}
