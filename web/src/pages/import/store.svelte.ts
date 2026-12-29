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
  serverOf,
} from './parse';
import { isLive as live, isSimple, ready } from './progress';
import { reviews } from './reviews.svelte';
import { servers, siteOf, type Site } from './servers.svelte';

export type Draft = {
  key: string;
  name: string;
  kind: Site;
  url?: string;
  file?: File;
  path?: string;
  title: string;
  artist: string;
  lang: Lang | '';
  lyrics: string;
  keep_video: boolean;
  /** Add to the queue once processed */
  enqueue: boolean;
  thumbnail?: string | null;
  /** Reading the video's title and cover */
  peeking?: boolean;
  /** The library already has this song */
  song_id?: string | null;
  busy: boolean;
  sent: number;
  error: string | null;
  /** Cannot be imported, only removed */
  blocked?: boolean;
  /** Playlist the video belongs to */
  list?: string | null;
  /** The file name does not reveal the song */
  nameless?: boolean;
  /** Content prefilled from the file name. Not sent if unchanged, so file tags take precedence. */
  filled?: {
    title: string;
    artist: string;
  };
};
/** Checklist after expanding several links or a playlist. */
export type Batch = {
  urls: string[];
  phase: 'loading' | 'ready' | 'sending';
  error: string | null;
  hits: SearchHit[];
  missing: number;
};
/** One .kara file. */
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
/** '' adds to no playlist; 'new' creates one; anything else is a playlist id. */
export type Target = string;
const WEB: Site[] = ['youtube', 'bilibili'];
export const codeText = errorText;

/** Import page state. Search results and the preparation list are kept after leaving the page. */
class Imports {
  q = $state('');
  searched = $state('');
  pending = $state.raw<Site[]>([]);
  hits = $state.raw<SearchHit[]>([]);
  errors = $state.raw<Partial<Record<Site, ErrorCode>>>({});
  site = $state<Site>('all');
  drafts = $state<Draft[]>([]);
  jobs = $state.raw<ImportJob[]>([]);
  loaded = $state(false);
  failed = $state(false);
  /** Video URL to the job created by this page. */
  private started = $state.raw<Record<string, string>>({});
  private uploads = new Map<string, AbortController>();
  /** Jobs with their steps expanded. */
  opened = $state.raw<Set<string>>(new Set());
  toggle(id: string) {
    const s = new Set(this.opened);
    if (!s.delete(id)) s.add(id);
    this.opened = s;
  }
  /** Songs with unreliable lyrics. */
  doubt = $state.raw<Record<string, boolean>>({});
  batch = $state.raw<Batch | null>(null);
  picked = $state.raw<Set<string>>(new Set());
  target = $state<Target>('');
  /** When coming from a playlist, every song imported this time is added to it. */
  into = $state.raw<Playlist | null>(null);
  listName = $state('');
  lists = $state.raw<Playlist[]>([]);
  packs = $state<Pack[]>([]);
  tidying = $state(false);
  private reading?: AbortController;
  private abort?: AbortController;
  private timer?: ReturnType<typeof setTimeout>;
  private users = 0;
  get shown() {
    return this.site === 'all' ? this.hits : this.hits.filter((h) => siteOf(h) === this.site);
  }
  /** Platforms still searching within the current filter. */
  get waiting() {
    return this.pending.filter((p) => this.site === 'all' || p === this.site);
  }
  jobOf(url: string) {
    const id = this.started[url];
    return id ? this.jobs.find((j) => j.id === id) : undefined;
  }
  /** When the last action was a search, results go above the checklist and song files. */
  searchFirst = $state(false);
  /**
   * The platforms are queried separately (Bilibili about 1 second, YouTube about 4), and whichever
   * arrives first is shown first. So are the connected music servers.
   */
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
    const a = (this.abort = new AbortController());
    await Promise.all([
      this.ask(q, WEB, a),
      servers.ready().then((ids) => {
        if (![...WEB, ...ids].includes(this.site)) this.site = 'all';
        return a.signal.aborted ? undefined : this.ask(q, ids, a);
      }),
    ]);
  }
  private async ask(q: string, sites: Site[], a: AbortController) {
    this.pending = [...new Set([...this.pending, ...sites])];
    this.errors = Object.fromEntries(
      Object.entries(this.errors).filter(([p]) => !sites.includes(p)),
    );
    await Promise.all(
      sites.map(async (p) => {
        try {
          const r = await (WEB.includes(p)
            ? api.search(q, p, a.signal)
            : api.searchServer(q, p, a.signal));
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

  /**
   * Tools to download before searching or reading links. After consent and download, continue from
   * where it stopped.
   */
  need = $state.raw<NeededItem[]>([]);
  /** Download progress; null when not downloading. */
  getting = $state<number | null>(null);
  /** Already downloaded and waiting for the antivirus check; resumes automatically. */
  scanning = $state(false);
  private redo = new Map<string, () => unknown>();
  lack(e: unknown, key: string, again: () => unknown) {
    if (!(e instanceof ApiFail) || e.code !== 'tools_missing') return;
    this.redo.set(key, again);
    this.need = [...new Map([...this.need, ...e.items].map((i) => [i.id, i])).values()];
    void this.follow();
  }
  /**
   * Tools are already downloading (started by first-time setup or the settings page): no need to
   * press again; follow the progress and continue automatically when done.
   */
  async follow() {
    if (this.getting !== null || !this.need.length) return;
    const ids = this.need.map((i) => i.id);
    try {
      const items = (await api.modelPlan()).items.filter((i) => ids.includes(i.id));
      if (this.getting === null && items.some((i) => i.state === 'downloading'))
        await this.getTools(ids, false);
    } catch {
      /* Guests cannot read download progress; the owner handles it */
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
        // Items later in line show as not downloaded at first; if nothing happens for long, it was
        // stopped.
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
      kind: siteOf(h),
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
  /**
   * Fill in the link's video title and cover, and whether the library already has it. Failing to
   * read them does not affect importing.
   */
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

  /** Start importing. On success it moves from the preparation list to the progress list. */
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
        ...(d.url && serverOf(d.url) ? { shown_title: d.name } : {}),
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
  /** A pasted video link: the video that is read is treated as one search result. */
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
  /** Why the link could not be read. */
  linkWhy = $state('');
  /**
   * Request a song: queued right away and sung once ready. Whether to keep it in the library
   * afterwards is changed in the panel shown after requesting or in the queue.
   */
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
  /** Older servers ignore mode, so confirm from the returned job that it really changed. */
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
  /**
   * How to handle a missing model. When other songs are waiting on the same decision, offer to
   * apply it to all.
   */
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
  /**
   * After waiting too long for graphics card memory, switch the models to "balanced". Waiting jobs
   * carry on with the new models.
   */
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
  /** When the compute host is unreachable, process on this computer instead. */
  async runHere(j: ImportJob) {
    try {
      this.put(await api.retryImport(j.id, { local: true }));
      this.poll();
    } catch (e) {
      toast(codeText(e), 'bad');
    }
  }
  /**
   * After completion, check once whether the lyrics are reliable and prompt only if a check is
   * needed.
   */
  async check(id: string) {
    if (id in this.doubt) return;
    this.doubt = { ...this.doubt, [id]: false };
    try {
      const s = await api.song(id);
      if (s.mode !== 'simple' && s.quality.needs_review) this.doubt = { ...this.doubt, [id]: true };
    } catch {
      /* Only a hint; show nothing if it cannot be queried */
    }
  }
  /**
   * Start them in order to avoid uploading too many files at once. Stop when the server rate
   * limits, leaving the rest in the list.
   */
  async startAll() {
    for (const d of this.drafts.filter((x) => !x.song_id)) {
      const mine = this.drafts.find((x) => x.key === d.key);
      if (mine && !(await this.start(mine)) && mine.error === t('error.rate_limited')) return;
    }
  }

  // ---- Multiple links and playlists ----
  /** Add to the checklist after expanding; append when the list is already open. */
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
  /** When the info cannot be read, single video links can still be imported one by one. */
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
  /** Songs already in the library need to be sent only when they are to be added to a playlist. */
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
      // Select the new playlist right after creating it, so retrying after a failed send does not
      // create it again.
      if (this.target === 'new') {
        const l = await api.createPlaylist({ name: this.listName.trim() });
        this.lists = [...this.lists, l];
        this.target = l.id;
      }
      const name = this.lists.find((l) => l.id === this.target)?.name;
      // The server accepts at most 200 songs at a time. On failure partway, the ones already sent
      // are unticked, so pressing again sends only the rest.
      let sent = 0;
      for (let i = 0; i < chosen.length; i += 200) {
        const part = chosen.slice(i, i + 200),
          jobs = await api.importBatch(
            part.map((h) => ({
              source: { type: 'url' as const, url: h.url },
              mode: 'full' as const,
              temporary: false,
              // Its address says nothing to people.
              ...(serverOf(h.url) ? { shown_title: h.title } : {}),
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

  // ---- Song files .kara ----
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
  /** Upload one file at a time. */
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
  /** Uploading depends on this page; closing it interrupts the upload. */
  get uploading() {
    return (
      this.packs.some((p) => p.phase === 'upload') || this.drafts.some((d) => d.busy && !!d.file)
    );
  }

  // ---- Batch actions ----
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
  /** For finished jobs, the server's DELETE removes only the record; songs are unaffected. */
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

  /** Receive progress while the page is in use; returns a stop function. */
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
  /** After completion, mark the search result as already in the library. */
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
  /** A backup besides the WebSocket: read every 3 seconds while jobs are running. */
  private poll() {
    clearTimeout(this.timer);
    if (this.users && (this.failed || this.jobs.some(live)))
      this.timer = setTimeout(() => this.load(), 3000);
  }
  /** The job was replaced by a new one; the old one is no longer shown. */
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
/** Requesting a song needs only the id and title. */
export const enqueue = (id: string, title: string) =>
  askAdd.want({ id, title }, {}, (who) => room.enqueue({ id, title }, who));
