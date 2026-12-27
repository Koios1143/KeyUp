/** 正在匯出與剛完成的檔案。離開匯出畫面後繼續做；一次做一個，其餘排隊。這裡不載入編碼用的程式，每一頁都會用到它。 */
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
  /** 哪一次演唱 */ take: string;
  title: string;
  sound: boolean;
  state: 'wait' | 'run' | 'done' | 'failed';
  progress: Progress | null;
  result: Result | null;
  url: string;
  error: string | null;
};
/** 下載可能還在進行，晚一點才刪掉檔案。 */
const LATER = 60_000;
/** 這裡不能載入 `ExportFail`，所以看代碼的型別；瀏覽器自己的錯誤代碼是數字。 */
const why = (e: unknown) => {
  const code = (e as ExportFail | null)?.code as FailCode | undefined;
  return typeof code === 'string' && !(e instanceof ApiFail)
    ? t(`take.fail.${code}`)
    : errorText(e);
};

export class Exports {
  items = $state.raw<Item[]>([]);
  /** 有人在唱歌，先讓出效能 */ paused = $state(false);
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
  /** 失敗後再做一次，排在最後面。 */
  retry(id: number) {
    const i = this.items.find((x) => x.id === id);
    if (i?.state !== 'failed') return;
    this.items = [
      ...this.items.filter((x) => x !== i),
      { ...i, state: 'wait', error: null, progress: null },
    ];
    this.next();
  }
  /** 取消正在做的或排隊中的，或收起已經結束的。 */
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
/** 在 App 呼叫一次。`singing` 是這個分頁的舞台正在播放；同一個瀏覽器的其他分頁也會讓出效能。 */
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
