import {
  api,
  ApiFail,
  type BackgroundItem,
  type Backgrounds as Payload,
  type ErrorCode,
} from '@/lib/api';
import { t } from '@/lib/i18n';
import { socket } from '@/lib/state/socket';
import { toast } from '@/lib/state/toast.svelte';
import { sendFile } from '../import/files';
import { moved } from './grid';
import { errorText, store } from './store.svelte';

export const MAX_FILES = 200,
  MAX_BYTES = 500 * 1024 * 1024,
  ACCEPT =
    'image/jpeg,image/png,image/webp,video/mp4,video/webm,video/quicktime,video/x-matroska,video/matroska,.mov,.mkv';
export type Failed = {
  id: number;
  file: File;
  why: string;
  /** 再試一次可能會成功 */ again: boolean;
};
/** 再試一次也不會成功的原因。 */
const FINAL: ErrorCode[] = [
  'unsupported_format',
  'file_too_large',
  'invalid_input',
  'forbidden',
  'unauthorized',
];
/** 上傳前就能知道的問題。內容是否正確仍由伺服器判斷；瀏覽器不認得類型時照樣送出。 */
export const refuse = (f: Pick<File, 'type' | 'size'>) =>
  f.type && !ACCEPT.split(',').includes(f.type)
    ? 'type'
    : f.size > MAX_BYTES
      ? 'size'
      : f.size === 0
        ? 'empty'
        : null;

/** 輪播背景的檔案。放在模組裡，離開這一頁後仍會繼續上傳。 */
class Backgrounds {
  list = $state.raw<BackgroundItem[] | null>(null);
  error = $state<string | null>(null);
  /** 正在上傳的檔案。`p` 到 1 之後是主機在處理，影片轉檔可能要好幾分鐘。 */ now = $state<{
    name: string;
    p: number;
  } | null>(null);
  /** 這一批的進度。 */ done = $state(0);
  total = $state(0);
  failed = $state.raw<Failed[]>([]);
  private queue: File[] = [];
  private abort: AbortController | null = null;
  private n = 0;
  private chain: Promise<unknown> = Promise.resolve();
  /** 還在等伺服器確認的順序。確認前不採用別處送來的清單，畫面才不會跳回去。 */ private ahead:
    string[] | null = null;
  private put(b: Payload) {
    if (!this.ahead) this.list = b.items;
    void store.settled().then(() => {
      if (store.s) store.s = { ...store.s, backgrounds: b.settings };
    });
  }
  async load() {
    this.error = null;
    try {
      this.put(await api.backgrounds());
    } catch (e) {
      this.error = errorText(e);
    }
  }
  /** 畫面開著時，跟著其他裝置的修改。 */
  open() {
    void this.load();
    return socket.on('backgrounds_changed', (m) => this.put(m.backgrounds));
  }
  private fail(file: File, why: string, again: boolean) {
    this.failed = [...this.failed, { id: ++this.n, file, why, again }];
  }
  add(files: File[]) {
    if (!files.length) return;
    const busy = !!this.abort;
    if (!busy) this.done = this.total = 0;
    let room = MAX_FILES - (this.list?.length ?? 0) - this.queue.length - (this.now ? 1 : 0);
    for (const f of files) {
      const bad = refuse(f);
      if (bad) this.fail(f, t(`settings.bg.bad.${bad}`), false);
      else if (room <= 0) this.fail(f, t('settings.bg.bad.count', { n: MAX_FILES }), true);
      else {
        room--;
        this.queue.push(f);
        this.total++;
      }
    }
    if (!busy && this.queue.length) void this.run();
  }
  private async run() {
    const a = (this.abort = new AbortController());
    for (let f = this.queue.shift(); f; f = this.queue.shift()) {
      this.now = { name: f.name, p: 0 };
      try {
        const item = await sendFile<BackgroundItem>(
          '/backgrounds',
          f,
          (p) => {
            if (this.now) this.now = { ...this.now, p };
          },
          a.signal,
        );
        this.list = [...(this.list ?? []).filter((x) => x.id !== item.id), item];
      } catch (e) {
        if (a.signal.aborted) break;
        const code = e instanceof ApiFail ? e.code : 'internal';
        const lost = code === 'offline' && this.now?.p === 1; // 主機會繼續做完，重傳會變成兩份
        this.fail(
          f,
          lost
            ? t('settings.bg.bad.lost')
            : errorText(e, {
                unsupported_format: t('settings.bg.bad.type'),
                file_too_large: t('settings.bg.bad.size'),
                invalid_input: t('settings.bg.bad.long'),
                tools_missing: t('settings.bg.bad.tools'),
              }),
          !lost && !FINAL.includes(code),
        );
        // 沒有空間、已滿或連不上時，其餘的檔案也會失敗
        if (code === 'disk_full' || code === 'background_limit' || code === 'offline') {
          for (const x of this.queue.splice(0)) this.fail(x, errorText(e), true);
        }
      }
      this.done++;
    }
    this.now = null;
    this.abort = null;
  }
  stop() {
    this.queue = [];
    this.abort?.abort();
  }
  dismiss(id: number) {
    this.failed = this.failed.filter((x) => x.id !== id);
  }
  retry() {
    const again = this.failed.filter((x) => x.again);
    this.failed = this.failed.filter((x) => !x.again);
    this.add(again.map((x) => x.file));
  }
  async remove(b: BackgroundItem) {
    try {
      await api.deleteBackground(b.id);
    } catch (e) {
      if (!(e instanceof ApiFail && e.code === 'not_found')) {
        toast(errorText(e), 'bad');
        return;
      }
    }
    this.list = (this.list ?? []).filter((x) => x.id !== b.id);
    toast(t('settings.bg.removed', { name: b.name }));
  }
  /** 先顯示新的順序再送出；失敗時改用伺服器的順序。 */
  move(from: number, to: number) {
    if (!this.list || from === to) return;
    this.list = moved(this.list, from, to);
    const order = (this.ahead = this.list.map((x) => x.id));
    this.chain = this.chain.then(async () => {
      if (this.ahead !== order) return; // 後面又移動過，只送最後的順序
      try {
        const r = await api.orderBackgrounds(order);
        if (this.ahead === order) {
          this.ahead = null;
          this.put(r);
        }
      } catch (e) {
        this.ahead = null;
        toast(errorText(e, { conflict: t('settings.bg.changed') }), 'bad');
        await this.load();
      }
    });
  }
}
export const backgrounds = new Backgrounds();
