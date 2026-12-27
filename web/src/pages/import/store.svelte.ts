import { askAdd } from '@/app/queue/ask.svelte';
import { ordered } from '@/app/queue/ordered.svelte';
import { which } from '@/app/queue/which.svelte';
import {
  api,
  ApiFail,
  type ErrorCode,
  type ImportJob,
  type ArchiveInfo,
  type ImportSource,
  type Lang,
  type ModelAnswer,
  type NeededItem,
  type OnDuplicate,
  type Playlist,
  type SearchHit,
  type Song,
} from '@/lib/api';
import { errorText } from '@/lib/api/error';
import { lang, t } from '@/lib/i18n';
import { room } from '@/lib/state/room.svelte';
import { session } from '@/lib/state/session.svelte';
import { socket } from '@/lib/state/socket';
import { held, why } from '@/lib/progress';
import { toast } from '@/lib/state/toast.svelte';
import { lyricsTooBig } from '@/lib/ui/lyrics';
import { canKeep, tooLong } from './allowed';
import { readText, upload, type Picked } from './files';
import { patchOf } from '../settings/options';
import { store } from '../settings/store.svelte';
import {
  guess,
  isArchive,
  listKind,
  listOf,
  merge,
  nameless,
  pair,
  platformOf,
  type Platform,
} from './parse';
import { isLive as live, isSimple, ready } from './progress';
import { reviews } from './reviews.svelte';

export type Draft = {
  key: string;
  name: string;
  kind: Platform | 'local';
  url?: string;
  file?: File;
  path?: string;
  title: string;
  artist: string;
  lang: Lang | '';
  lyrics: string;
  keep_video: boolean;
  /** 處理好就排進待唱清單 */ enqueue: boolean;
  thumbnail?: string | null;
  /** 正在讀取影片的名稱與封面 */ peeking?: boolean;
  /** 曲庫已經有這首 */ song_id?: string | null;
  busy: boolean;
  sent: number;
  error: string | null;
  /** 不能匯入，只能移除 */ blocked?: boolean;
  /** 影片所屬的播放清單 */ list?: string | null;
  /** 檔名看不出是哪首歌 */ nameless?: boolean;
  /** 從檔名預填的內容。沒有改動就不送出，讓檔案標籤優先。 */ filled?: {
    title: string;
    artist: string;
  };
};
/** 多個連結或播放清單展開後的勾選清單。 */
export type Batch = {
  urls: string[];
  phase: 'loading' | 'ready' | 'sending';
  error: string | null;
  hits: SearchHit[];
  missing: number;
};
/** 一個 .kara 檔。 */
export type Pack = {
  key: string;
  name: string;
  file: File;
  phase: 'upload' | 'read' | 'ready' | 'import' | 'done' | 'error';
  sent: number;
  eta: number | null;
  id: string | null;
  info: ArchiveInfo | null;
  picked: Set<number>;
  dup: OnDuplicate;
  list: boolean;
  listName: string;
  error: string | null;
  songs: Song[];
};
/** '' 不加入歌單；'new' 建立新歌單；其他為歌單 id。 */
export type Target = string;
export type Site = 'youtube' | 'bilibili';
export const codeText = errorText;

/** 匯入頁狀態。離開頁面後搜尋結果與準備清單仍保留。 */
class Imports {
  q = $state('');
  searched = $state('');
  pending = $state.raw<Site[]>([]);
  hits = $state.raw<SearchHit[]>([]);
  errors = $state.raw<Partial<Record<Site, ErrorCode>>>({});
  site = $state<'all' | Site>('all');
  drafts = $state<Draft[]>([]);
  jobs = $state.raw<ImportJob[]>([]);
  loaded = $state(false);
  failed = $state(false);
  /** 影片網址 → 由這個頁面建立的工作。 */
  private started = $state.raw<Record<string, string>>({});
  private uploads = new Map<string, AbortController>();
  /** 展開步驟的工作。 */
  opened = $state.raw<Set<string>>(new Set());
  toggle(id: string) {
    const s = new Set(this.opened);
    if (!s.delete(id)) s.add(id);
    this.opened = s;
  }
  /** 歌詞不可靠的歌。 */
  doubt = $state.raw<Record<string, boolean>>({});
  batch = $state.raw<Batch | null>(null);
  picked = $state.raw<Set<string>>(new Set());
  target = $state<Target>('');
  /** 從歌單進來時，這次匯入的歌都加入這張歌單。 */ into = $state.raw<Playlist | null>(null);
  listName = $state('');
  lists = $state.raw<Playlist[]>([]);
  packs = $state<Pack[]>([]);
  tidying = $state(false);
  private reading?: AbortController;
  private abort?: AbortController;
  private timer?: ReturnType<typeof setTimeout>;
  private users = 0;
  get shown() {
    return this.site === 'all' ? this.hits : this.hits.filter((h) => h.platform === this.site);
  }
  /** 目前篩選範圍內還在搜尋的平台。 */
  get waiting() {
    return this.pending.filter((p) => this.site === 'all' || p === this.site);
  }
  jobOf(url: string) {
    const id = this.started[url];
    return id ? this.jobs.find((j) => j.id === id) : undefined;
  }
  /** 最後一個動作是搜尋時，結果排在勾選清單與歌曲檔之前。 */
  searchFirst = $state(false);
  /** 兩個平台分開查詢（Bilibili 約 1 秒、YouTube 約 4 秒），先到的先顯示。 */
  async search(q: string) {
    q = q.trim();
    this.abort?.abort();
    this.hits = [];
    this.errors = {};
    this.searched = q;
    this.pending = [];
    this.searchFirst = !!q;
    if (this.getting === null) {
      for (const k of [...this.redo.keys()]) if (k !== 'resolve') this.redo.delete(k);
      if (!this.redo.size) this.need = [];
    }
    if (!q) return;
    await this.ask(q, ['youtube', 'bilibili'], (this.abort = new AbortController()));
  }
  private async ask(q: string, sites: Site[], a: AbortController) {
    this.pending = [...new Set([...this.pending, ...sites])];
    this.errors = Object.fromEntries(
      Object.entries(this.errors).filter(([p]) => !sites.includes(p as Site)),
    );
    await Promise.all(
      sites.map(async (p) => {
        try {
          const r = await api.search(q, p, a.signal);
          if (a.signal.aborted) return;
          this.hits = merge(this.hits, r);
        } catch (e) {
          if (a.signal.aborted) return;
          this.lack(e, `search ${p}`, () => (a.signal.aborted ? undefined : this.ask(q, [p], a)));
          this.errors = { ...this.errors, [p]: e instanceof ApiFail ? e.code : 'internal' };
        }
        this.pending = this.pending.filter((x) => x !== p);
      }),
    );
  }
  clear() {
    this.q = '';
    this.search('');
  }

  /** 搜尋或讀取連結前要先下載的工具。同意並下載完後，從停下的地方繼續。 */
  need = $state.raw<NeededItem[]>([]);
  /** 下載進度；沒有在下載時為 null。 */ getting = $state<number | null>(null);
  /** 已經下載、正在等防毒軟體檢查；會自動繼續。 */ scanning = $state(false);
  private redo = new Map<string, () => unknown>();
  lack(e: unknown, key: string, again: () => unknown) {
    if (!(e instanceof ApiFail) || e.code !== 'tools_missing') return;
    this.redo.set(key, again);
    this.need = [...new Map([...this.need, ...e.items].map((i) => [i.id, i])).values()];
    void this.follow();
  }
  /** 工具已經在下載（首次設定或設定頁開始的）：不必再按一次，跟著進度，完成後自動繼續。 */
  async follow() {
    if (this.getting !== null || !this.need.length) return;
    const ids = this.need.map((i) => i.id);
    try {
      const items = (await api.modelPlan()).items.filter((i) => ids.includes(i.id));
      if (this.getting === null && items.some((i) => i.state === 'downloading'))
        await this.getTools(ids, false);
    } catch {
      /* 訪客讀不到下載進度，由擁有者處理 */
    }
  }
  async getTools(ids: string[], install = true) {
    if (this.getting !== null) return;
    this.getting = 0;
    try {
      if (install) await api.installModels(ids);
      for (let idle = 0; ;) {
        const items = (await api.modelPlan()).items.filter((i) => ids.includes(i.id));
        const failed = items.find((i) => i.state === 'failed');
        if (failed) {
          toast([t('import.tools.failed'), why(failed)].filter(Boolean).join(''), 'bad');
          return;
        }
        this.scanning = items.some(held);
        if (items.every((i) => i.state === 'ready')) break;
        // 排在後面的項目會先顯示為未下載；一直沒有動靜就是被停止了。
        idle = items.some((i) => i.state === 'downloading') ? 0 : idle + 1;
        if (idle > 5) return;
        this.getting =
          items.reduce((n, i) => n + (i.state === 'ready' ? 1 : i.progress) * i.bytes, 0) /
          items.reduce((n, i) => n + i.bytes, 0);
        await new Promise((r) => setTimeout(r, 1000));
      }
      const again = [...this.redo.values()];
      this.redo.clear();
      this.need = [];
      for (const f of again) void f();
    } catch (e) {
      toast(codeText(e), 'bad');
    } finally {
      this.getting = null;
      this.scanning = false;
    }
  }

  private draft(p: Partial<Draft> & Pick<Draft, 'key' | 'name' | 'kind'>): Draft {
    return {
      title: '',
      artist: '',
      lang: '',
      lyrics: '',
      keep_video: true,
      enqueue: false,
      busy: false,
      sent: 0,
      error: null,
      ...p,
    };
  }
  fromHit(h: SearchHit) {
    return this.draft({
      key: h.url,
      name: h.title,
      kind: h.platform === 'local' ? 'other' : h.platform,
      url: h.url,
      thumbnail: h.thumbnail,
    });
  }
  private push(list: Draft[]) {
    const seen = new Set(this.drafts.map((d) => d.key));
    this.drafts = [...list.filter((d) => !seen.has(d.key)), ...this.drafts];
  }
  addUrls(list: string[]) {
    this.push(
      list.map((url) => {
        const kind = platformOf(url),
          error = kind === 'other' && !session.isOwner ? t('import.other_owner') : null;
        return this.draft({
          key: url,
          name: url,
          kind,
          url,
          error,
          blocked: !!error,
          list: listOf(url),
        });
      }),
    );
    for (const url of list) void this.peek(url);
  }
  /** 補上連結的影片名稱與封面，以及曲庫是否已有。讀不到也不影響匯入。 */
  private async peek(url: string) {
    const find = () => this.drafts.find((d) => d.key === url);
    let d = find();
    if (!d || d.blocked || d.peeking || d.thumbnail) return;
    d.peeking = true;
    try {
      const h = (await api.resolveLinks(url))[0];
      d = find();
      if (h && d) {
        d.name = h.title || d.name;
        d.thumbnail = h.thumbnail;
        d.song_id = h.song_id;
        const long = tooLong(h.duration_ms);
        if (long) {
          d.error = long;
          d.blocked = true;
        }
      }
    } catch (e) {
      this.lack(e, `peek ${url}`, () => this.peek(url));
    }
    d = find();
    if (d) d.peeking = false;
  }
  addPath(path: string) {
    this.push([
      this.draft({
        key: path,
        name: path.split(/[\\/]/).pop() || path,
        kind: 'local',
        path,
        ...named(path.split(/[\\/]/).pop() || path),
      }),
    ]);
  }
  async addFiles(files: Picked[]) {
    const archives = files.filter((f) => isArchive(f.name));
    this.addPacks(archives);
    if (archives.length === files.length) return;
    const { items, skipped } = pair(files.filter((f) => !isArchive(f.name)));
    this.push(
      await Promise.all(
        items.map(async ({ file: f, lyrics }) =>
          this.draft({
            key: `${f.path}:${f.file.size}`,
            name: f.name,
            kind: 'local',
            file: f.file,
            ...named(f.name),
            lyrics: lyrics ? await readText(lyrics.file) : '',
          }),
        ),
      ),
    );
    if (!items.length && !archives.length) toast(t('import.nothing'), 'bad');
    else if (skipped) toast(t('import.skipped', { n: skipped }));
  }
  drop(key: string) {
    this.uploads.get(key)?.abort();
    this.drafts = this.drafts.filter((d) => d.key !== key);
  }

  /** 開始匯入。成功後從準備清單移到進度清單。 */
  async start(d: Draft): Promise<boolean> {
    if (d.busy || d.blocked) return false;
    if (lyricsTooBig(d.lyrics)) {
      d.error = t('editor.source.too_big');
      return false;
    }
    d.busy = true;
    d.error = null;
    d.sent = 0;
    try {
      let source: ImportSource;
      if (d.file) {
        const c = new AbortController();
        this.uploads.set(d.key, c);
        source = {
          type: 'upload',
          upload_id: (
            await upload(
              d.file,
              (p) => {
                d.sent = p;
              },
              c.signal,
            )
          ).upload_id,
        };
      } else source = d.path ? { type: 'file', path: d.path } : { type: 'url', url: d.url! };
      const own = !d.filled || d.title !== d.filled.title || d.artist !== d.filled.artist;
      const job = await api.importSong({
        source,
        title: (own && d.title.trim()) || null,
        artist: (own && d.artist.trim()) || null,
        lang: d.lang || null,
        keep_video: d.keep_video ? null : false,
        lyrics: d.lyrics.trim() || null,
        enqueue_room: d.enqueue ? (room.room?.id ?? null) : null,
        mode: 'full',
        temporary: false,
        playlist_id: this.into?.id ?? null,
      });
      if (d.enqueue) which.expect(job);
      else reviews.expect(job);
      this.put(job);
      if (d.url) this.started = { ...this.started, [d.url]: job.id };
      this.drafts = this.drafts.filter((x) => x.key !== d.key);
      this.poll();
      return true;
    } catch (e) {
      d.busy = false;
      if ((e as Error).name !== 'AbortError') {
        d.error = codeText(e);
        if (!this.drafts.some((x) => x.key === d.key)) toast(d.error, 'bad');
      }
      return false;
    } finally {
      this.uploads.delete(d.key);
    }
  }
  /** 貼上的影片連結：讀到的影片當成一筆搜尋結果。 */
  async link(q: string, url: string) {
    this.search('');
    this.searched = q;
    const site: Site = platformOf(url) === 'bilibili' ? 'bilibili' : 'youtube',
      a = (this.abort = new AbortController());
    this.linkWhy = '';
    if (platformOf(url) === 'other' && !session.isOwner) {
      this.linkWhy = t('import.other_owner');
      return;
    }
    this.pending = [site];
    try {
      const r = await api.resolveLinks(url, a.signal);
      if (a.signal.aborted) return;
      this.hits = r.slice(0, 1);
      if (!r.length) this.linkWhy = t('order.list.none');
    } catch (e) {
      if (a.signal.aborted) return;
      this.lack(e, 'link', () => (a.signal.aborted ? undefined : this.link(q, url)));
      this.linkWhy = codeText(e);
    }
    this.pending = [];
  }
  /** 連結讀不到的原因。 */
  linkWhy = $state('');
  /** 點歌：馬上排進待唱清單，準備好就能唱。唱完要不要留在曲庫，在點歌後的面板或待唱清單裡改。 */
  async playOnce(h: SearchHit) {
    try {
      const job = await api.importSong({
        source: { type: 'url', url: h.url },
        enqueue_room: room.room?.id ?? 'local',
        mode: 'full',
        temporary: true,
        duration_ms: h.duration_ms ?? null,
        shown_title: h.title,
        keep: ordered.keep,
      });
      this.started = { ...this.started, [h.url]: job.id };
      which.expect(job);
      this.put(job);
      this.poll();
      ordered.expect(job);
    } catch (e) {
      toast(codeText(e), 'bad');
    }
  }
  async keep(j: ImportJob) {
    try {
      await api.patchSong(j.song_id!, { temporary: false });
      const n = { ...j, temporary: false };
      this.put(n);
      toast(t('import.kept', { title: j.title }));
    } catch (e) {
      toast(codeText(e), 'bad');
    }
  }
  /** 舊版伺服器會忽略 mode，所以從回傳的工作確認真的改了。 */
  async toSimple(j: ImportJob) {
    try {
      const n = await api.retryImport(j.id, { mode: 'simple' });
      if (n.id !== j.id) this.jobs = this.jobs.filter((x) => x.id !== j.id);
      this.put(n);
      this.poll();
      if (isSimple(n)) toast(t('import.simple_on', { title: n.title }));
      else toast(t('import.simple_failed'), 'bad');
    } catch (e) {
      toast(codeText(e), 'bad');
    }
  }
  /** 缺少模型時的處理方式。還有其他歌在等同樣的決定時，提供一次套用。 */
  async answerModels(j: ImportJob, answer: ModelAnswer, all = false): Promise<boolean> {
    try {
      this.put(await api.answerModels(j.id, answer, all));
      this.poll();
    } catch (e) {
      toast(codeText(e), 'bad');
      return false;
    }
    const rest = this.jobs.filter(
      (x) =>
        x.id !== j.id &&
        x.needs_models &&
        !x.host &&
        (answer === 'use_installed' ? x.needs_models.can_use_installed : x.needs_models.can_skip),
    );
    if (answer !== 'download' && !all && rest.length && session.me?.profile.role !== 'guest')
      toast(t('import.need.rest', { n: rest.length }), 'info', {
        label: t('import.need.rest_do'),
        run: () => void this.answerModels(rest[0], answer, true),
      });
    return true;
  }
  /** 等顯示卡記憶體太久時，把模型改為「均衡」。正在等的工作會用新的模型接著做。 */
  async smaller() {
    try {
      const [o, s] = await Promise.all([api.modelOptions(), api.settings()]),
        { tier, overrides, split_backing } = o.presets.find((p) => p.id === 'balanced')!,
        n = await api.patchSettings({
          models: patchOf({ tier, overrides, split_backing }, s.models.overrides),
        });
      if (store.s) store.s = n;
      this.poll();
      toast(t('import.smaller.done', { name: t('settings.models.balanced.l') }));
    } catch (e) {
      toast(codeText(e), 'bad');
    }
  }
  /** 運算主機連不上時，改在這台處理。 */
  async runHere(j: ImportJob) {
    try {
      this.put(await api.retryImport(j.id, { local: true }));
      this.poll();
    } catch (e) {
      toast(codeText(e), 'bad');
    }
  }
  /** 完成後查一次歌詞是否可靠，需要檢查才提示。 */
  async check(id: string) {
    if (id in this.doubt) return;
    this.doubt = { ...this.doubt, [id]: false };
    try {
      const s = await api.song(id);
      if (s.mode !== 'simple' && s.quality.needs_review) this.doubt = { ...this.doubt, [id]: true };
    } catch {
      /* 只是提示，查不到就不顯示 */
    }
  }
  /** 依序開始，避免同時上傳太多檔案。伺服器限制次數時停下，其餘留在清單。 */
  async startAll() {
    for (const d of this.drafts.filter((x) => !x.song_id)) {
      const mine = this.drafts.find((x) => x.key === d.key);
      if (mine && !(await this.start(mine)) && mine.error === t('error.rate_limited')) return;
    }
  }

  // ---- 多個連結與播放清單 ----
  /** 展開後加到勾選清單；清單已開啟時接在後面。 */
  async resolve(urls: string[]) {
    this.searchFirst = false;
    this.reading?.abort();
    const a = (this.reading = new AbortController()),
      old = this.batch?.hits ?? [],
      ask = this.batch?.phase === 'loading' ? [...new Set([...this.batch.urls, ...urls])] : urls;
    this.batch = { urls: ask, phase: 'loading', error: null, hits: old, missing: 0 };
    if (!this.listName)
      this.listName = t('import.batch.default_name', {
        d: new Date().toLocaleDateString(lang(), { month: 'long', day: 'numeric' }),
      });
    this.loadLists();
    try {
      const r = await api.resolveLinks(ask.join('\n'), a.signal);
      if (a.signal.aborted) return;
      const seen = new Set(old.map((h) => h.url)),
        add = [...new Map(r.filter((h) => !seen.has(h.url)).map((h) => [h.url, h])).values()];
      const single = ask.every((u) => !isList(u));
      this.batch = {
        urls: ask,
        phase: 'ready',
        error: r.length ? null : t('import.batch.nothing'),
        hits: [...old, ...add],
        missing: single ? Math.max(0, ask.length - r.length) : 0,
      };
      this.picked = new Set([
        ...this.picked,
        ...add.filter((h) => !h.song_id && !tooLong(h.duration_ms)).map((h) => h.url),
      ]);
    } catch (e) {
      if (!a.signal.aborted)
        this.lack(e, 'resolve', () =>
          this.batch && !a.signal.aborted ? this.resolve(ask) : undefined,
        );
      if (!a.signal.aborted)
        this.batch = { urls: ask, phase: 'ready', error: codeText(e), hits: old, missing: 0 };
    }
  }
  closeBatch() {
    this.reading?.abort();
    this.batch = null;
    this.picked = new Set();
    this.target = this.into?.id ?? '';
    this.listName = '';
  }
  /** 讀不到資訊時，單一影片的連結仍可逐一匯入。 */
  batchToDrafts() {
    const u = (this.batch?.urls ?? []).filter((x) => !isList(x));
    this.closeBatch();
    this.addUrls(u);
  }
  async setInto(id: string | null) {
    this.into = null;
    if (id && canKeep()) {
      await this.loadLists();
      this.into = this.lists.find((l) => l.id === id) ?? null;
    }
    this.target = this.into?.id ?? '';
  }
  private async loadLists() {
    try {
      const me = session.me?.profile.id;
      this.lists = (await api.playlists()).filter((l) => l.collaborative || l.owner?.id === me);
    } catch {
      this.lists = [];
    }
  }
  /** 已在曲庫的歌只有要加入歌單時才需要送出。 */
  get chosen() {
    return (this.batch?.hits ?? []).filter(
      (h) => this.picked.has(h.url) && (!h.song_id || this.target) && !tooLong(h.duration_ms),
    );
  }
  async startBatch() {
    const b = this.batch,
      chosen = this.chosen;
    if (!b || !chosen.length || b.phase === 'sending') return;
    this.batch = { ...b, phase: 'sending', error: null };
    try {
      // 建立後立刻改選這張歌單，送出失敗再試時不會重複建立。
      if (this.target === 'new') {
        const l = await api.createPlaylist({ name: this.listName.trim() });
        this.lists = [...this.lists, l];
        this.target = l.id;
      }
      const name = this.lists.find((l) => l.id === this.target)?.name;
      // 伺服器一次最多收 200 首。中途失敗時，已送出的取消勾選，再按一次只送剩下的。
      let sent = 0;
      for (let i = 0; i < chosen.length; i += 200) {
        const part = chosen.slice(i, i + 200),
          jobs = await api.importBatch(
            part.map((h) => ({
              source: { type: 'url' as const, url: h.url },
              mode: 'full' as const,
              temporary: false,
            })),
            this.target || null,
          );
        if (jobs.length === part.length)
          this.started = {
            ...this.started,
            ...Object.fromEntries(part.map((h, n) => [h.url, jobs[n].id])),
          };
        const gone = new Set(part.map((h) => h.url));
        this.picked = new Set([...this.picked].filter((u) => !gone.has(u)));
        sent += jobs.length;
        jobs.toReversed().forEach((j) => {
          reviews.expect(j);
          this.put(j);
        });
      }
      this.closeBatch();
      this.poll();
      toast(
        name
          ? t('import.batch.sent_list', { n: sent, list: name })
          : t('import.batch.sent', { n: sent }),
      );
      if (sent < chosen.length)
        toast(t('import.batch.some_failed', { n: chosen.length - sent }), 'bad');
    } catch (e) {
      this.batch = { ...b, phase: 'ready', error: codeText(e) };
    }
  }

  // ---- 歌曲檔 .kara ----
  private addPacks(files: Picked[]) {
    if (files.length && !canKeep()) {
      toast(t('import.ar.members'), 'bad');
      return;
    }
    for (const f of files) {
      const key = `${f.path}:${f.file.size}`;
      if (this.packs.some((p) => p.key === key)) continue;
      this.packs.push({
        key,
        name: f.name,
        file: f.file,
        phase: 'upload',
        sent: 0,
        eta: null,
        id: null,
        info: null,
        picked: new Set(),
        dup: 'skip',
        list: true,
        listName: '',
        error: null,
        songs: [],
      });
    }
    this.pump();
  }
  private pumping = false;
  /** 一次上傳一個檔。 */
  private async pump() {
    if (this.pumping) return;
    this.pumping = true;
    for (let p; (p = this.packs.find((x) => x.phase === 'upload'));) await this.readPack(p);
    this.pumping = false;
  }
  private async readPack(p: Pack) {
    try {
      if (!p.id) {
        const c = new AbortController(),
          at = Date.now();
        this.uploads.set(p.key, c);
        p.id = (
          await upload(
            p.file,
            (x) => {
              p.sent = x;
              p.eta = x > 0.02 && x < 1 ? ((Date.now() - at) / x) * (1 - x) : null;
            },
            c.signal,
          )
        ).upload_id;
      }
      p.phase = 'read';
      const i = await api.archive(p.id);
      p.info = i;
      p.listName = i.playlist_name ?? '';
      p.list = !!i.playlist_name;
      p.picked = new Set(i.songs.filter((s) => !s.problem).map((s) => s.index));
      p.phase = 'ready';
    } catch (e) {
      if ((e as Error).name === 'AbortError') {
        this.dropPack(p.key);
        return;
      }
      p.phase = 'error';
      p.error = codeText(e);
    } finally {
      this.uploads.delete(p.key);
    }
  }
  retryPack(p: Pack) {
    p.error = null;
    p.phase = 'upload';
    p.sent = 0;
    this.pump();
  }
  dropPack(key: string) {
    this.uploads.get(key)?.abort();
    this.packs = this.packs.filter((p) => p.key !== key);
  }
  async importPack(p: Pack) {
    if (p.phase !== 'ready' || !p.id) return;
    p.phase = 'import';
    p.error = null;
    try {
      p.songs = await api.importArchive(p.id, {
        indexes: [...p.picked].sort((a, b) => a - b),
        on_duplicate: p.dup,
        playlist_name: p.list ? p.listName.trim() || null : null,
      });
      p.phase = 'done';
    } catch (e) {
      p.phase = 'ready';
      p.error = codeText(e);
    }
  }
  /** 上傳靠這個頁面進行，關閉會中斷。 */
  get uploading() {
    return (
      this.packs.some((p) => p.phase === 'upload') || this.drafts.some((d) => d.busy && !!d.file)
    );
  }

  // ---- 整批整理 ----
  private async each(
    list: ImportJob[],
    f: (j: ImportJob) => Promise<void>,
    done: (n: number) => string,
  ) {
    if (this.tidying) return;
    this.tidying = true;
    let n = 0,
      error: unknown = null;
    for (const j of list) {
      try {
        await f(j);
        n++;
      } catch (e) {
        error = e;
        if (e instanceof ApiFail && (e.code === 'offline' || e.code === 'rate_limited')) break;
      }
    }
    this.tidying = false;
    if (n) toast(done(n));
    if (error) toast(codeText(error), 'bad');
    this.load();
  }
  retryAll(list: ImportJob[]) {
    return this.each(
      list,
      async (j) => {
        const x = await api.retryImport(j.id);
        if (x.id !== j.id) this.jobs = this.jobs.filter((y) => y.id !== j.id);
        this.put(x);
      },
      (n) => t('import.retried', { n }),
    );
  }
  /** 對已結束的工作，伺服器的 DELETE 只移除紀錄，歌曲不受影響。 */
  clearDone(list: ImportJob[]) {
    return this.each(
      list,
      async (j) => {
        await api.cancelImport(j.id);
        this.jobs = this.jobs.filter((x) => x.id !== j.id);
      },
      (n) => t('import.cleared', { n }),
    );
  }
  cancelAll(list: ImportJob[]) {
    return this.each(
      list,
      async (j) => {
        await api.cancelImport(j.id);
        this.put({ ...j, state: 'cancelled', error: null, eta_ms: null });
      },
      (n) => t('import.cancelled_n', { n }),
    );
  }

  /** 頁面使用期間接收進度；回傳停止函式。 */
  use() {
    this.users++;
    this.load();
    const off = [
      socket.on('job', (m) => this.put(m.job)),
      socket.on('song_removed', (m) => {
        this.jobs = this.jobs.filter((j) => j.song_id !== m.song_id);
      }),
    ];
    return () => {
      off.forEach((f) => f());
      if (!--this.users) clearTimeout(this.timer);
    };
  }
  put(j: ImportJob) {
    reviews.put(j);
    const i = this.jobs.findIndex((x) => x.id === j.id);
    this.jobs = i < 0 ? [j, ...this.jobs] : this.jobs.with(i, j);
    if (j.song_id && (j.state === 'done' || ready(j))) this.mark(j);
  }
  /** 完成後把搜尋結果標成已在曲庫。 */
  private mark(j: ImportJob) {
    if (j.temporary) return;
    const url = Object.keys(this.started).find((u) => this.started[u] === j.id);
    if (url && this.hits.some((h) => h.url === url && !h.song_id))
      this.hits = this.hits.map((h) => (h.url === url ? { ...h, song_id: j.song_id } : h));
  }
  async load() {
    try {
      const list = await api.imports();
      reviews.set(list);
      this.jobs = list.sort((a, b) => b.created_at - a.created_at);
      list.forEach((j) => {
        if (j.song_id && ready(j)) this.mark(j);
      });
      this.failed = false;
    } catch {
      this.failed = true;
    }
    this.loaded = true;
    this.poll();
  }
  /** WebSocket 之外的保險：有進行中的工作時每 3 秒讀一次。 */
  private poll() {
    clearTimeout(this.timer);
    if (this.users && (this.failed || this.jobs.some(live)))
      this.timer = setTimeout(() => this.load(), 3000);
  }
  /** 工作換了一個新的，舊的不再顯示。 */
  forget(id: string) {
    reviews.forget(id);
    this.jobs = this.jobs.filter((j) => j.id !== id);
  }
  async cancel(j: ImportJob) {
    try {
      await api.cancelImport(j.id);
      if (live(j)) {
        this.put({ ...j, state: 'cancelled', error: null, eta_ms: null });
        toast(t('import.cancelled', { title: j.title }));
      }
    } catch (e) {
      toast(codeText(e), 'bad');
    }
    this.load();
  }
  async retry(j: ImportJob) {
    try {
      const n = await api.retryImport(j.id);
      if (n.id !== j.id) this.jobs = this.jobs.filter((x) => x.id !== j.id);
      this.put(n);
      this.poll();
    } catch (e) {
      toast(codeText(e), 'bad');
    }
  }
}
export { isLive, ready } from './progress';
const named = (name: string) => {
  if (nameless(name)) return { nameless: true };
  const g = guess(name);
  return { ...g, filled: g };
};
const isList = (u: string) => listKind(u) === 'list';
export const imports = new Imports();
/** 點歌只需要 id 與歌名。 */
export const enqueue = (id: string, title: string) =>
  askAdd.want({ id, title }, {}, (who) => room.enqueue({ id, title }, who));
