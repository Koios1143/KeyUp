import {
  api,
  ApiFail,
  get,
  type Chart,
  type ErrorCode,
  type F0Track,
  type ImportJob,
  type LyricConflict,
  type Song,
  type Tagged,
} from '@/lib/api';
import { t } from '@/lib/i18n';
import { toast } from '@/lib/state/toast.svelte';
import { quiet } from '@/lib/state/where.svelte';
import { dropDraft, fingerprint, readDraft, writeDraft, type Draft } from './draft';
import { History } from './history';
import { applyTaps, layOut } from './lyrics';
import {
  difference,
  flatten,
  fromChart,
  toChart,
  untimed,
  type Doc,
  type ELine,
  type EToken,
} from './model';
import { heard, suspects } from './notes';
import { Player } from './player.svelte';
import { fromRms, type Peaks } from './peaks';
import { Synth } from './synth';
import { TapSession } from './tap';
import { fit, show, zoomAt, type SnapMode, type View } from './time';
import { loadPeaks } from './waveform';

type Sel = { line: string | null; toks: ReadonlySet<number>; notes: ReadonlySet<number> };
const NONE: ReadonlySet<number> = new Set();
const EMPTY: Doc = { lines: [], notes: [], offset_ms: 0, beats_ms: [], conflicts: [] };
const pref = (k: string, v?: string) => {
  try {
    if (v === undefined) return localStorage.getItem(`kara_ed_${k}`);
    localStorage.setItem(`kara_ed_${k}`, v);
  } catch {
    /* Ignore */
  }
  return null;
};
export type Panel = 'lyrics' | 'conflicts' | 'offset';
/**
 * The version someone else saved and how it differs. `again`: run to apply your own content anyway;
 * when omitted it means saving.
 */
export type Clash = {
  chart: Chart;
  tag: string | null;
  lines: number;
  notes: number;
  again?: () => Promise<unknown>;
};
/** Compressed responses may carry a weak ETag. */
const same = (a: string | null, b: string | null) =>
  a?.replace(/^W\//, '') === b?.replace(/^W\//, '');

/** Editor state. All changes go through `run()`, so all of them can be undone. */
export class Editor {
  phase = $state<'loading' | 'ready' | 'missing' | 'failed'>('loading');
  error = $state<ErrorCode>('internal');
  song = $state.raw<Song | null>(null);
  doc = $state.raw<Doc>(EMPTY);
  f0 = $state.raw<F0Track | null>(null);
  peaks = $state.raw<Record<string, Peaks>>({});
  peaksBusy = $state(false);
  line = $state<string | null>(null);
  toks = $state.raw(NONE);
  notes = $state.raw(NONE);
  range = $state.raw<{ a: number; b: number } | null>(null);
  view = $state.raw<View>({ t0: 0, scale: 0.09, m1: 76, row: 14 });
  width = $state(1000);
  tool = $state<'select' | 'draw'>('select');
  snap = $state<SnapMode>((pref('snap') as SnapMode) || 'edge');
  ripple = $state(false);
  withNotes = $state(pref('with') === '1');
  follow = $state(true);
  guide = $state(false);
  panel = $state<Panel>('lyrics');
  tap = $state.raw<TapSession | null>(null);
  tapCount = $state(0);
  tapLatency = $state(Number(pref('latency') ?? 0) || 0);
  saving = $state(false);
  savedAt = $state(0);
  clash = $state.raw<Clash | null>(null);
  stale = $state.raw<Draft | null>(null);
  job = $state.raw<ImportJob | null>(null);
  undoLabel = $state<string | undefined>();
  redoLabel = $state<string | undefined>();
  private saved = $state.raw<Doc>(EMPTY);
  readonly player = new Player();
  readonly synth = new Synth();
  private history = new History<Doc, Sel>(EMPTY);
  private base = '';
  private version = 1;
  private savedConflicts: readonly LyricConflict[] = [];
  private dragging = false;
  private draftTimer?: ReturnType<typeof setTimeout>;
  private poll?: ReturnType<typeof setTimeout>;
  private abort = new AbortController();
  private warned = false;
  private dead = false;

  constructor(readonly id: string) {}
  readonly dirty = $derived(this.doc !== this.saved);
  readonly current: ELine | null = $derived(this.doc.lines.find((l) => l.id === this.line) ?? null);
  readonly token: EToken | null = $derived(
    this.toks.size === 1 ? (this.current?.tokens.find((x) => this.toks.has(x.id)) ?? null) : null,
  );
  readonly pending = $derived(this.doc.conflicts.filter((c) => !c.resolved));
  readonly odd = $derived(suspects(this.doc.notes));
  /** Simple mode: no separation or pitch, so only text and timing are edited. */
  readonly simple = $derived(this.song?.mode === 'simple');
  readonly untimed = $derived(untimed(this.doc));
  readonly duration = $derived(this.song?.duration_ms ?? 0);
  /**
   * The waveform follows the current track; without it, fall back to lead vocals, the original,
   * then volume.
   */
  readonly shownPeaks = $derived(
    this.peaks[
      this.player.source === 'instrumental' || this.player.source === 'backing'
        ? this.player.source
        : 'lead'
    ] ??
      this.peaks.lead ??
      this.peaks.original ??
      this.peaks.rms ??
      null,
  );

  async load() {
    this.phase = 'loading';
    try {
      const [song, got, conflicts, f0] = await Promise.all([
        api.song(this.id),
        api.chartAt(this.id).catch((e) => {
          if (e instanceof ApiFail && e.code === 'not_found') return null;
          throw e;
        }),
        api.conflicts(this.id).catch(() => []),
        api.f0(this.id).catch(() => null),
      ]);
      if (this.dead) return;
      this.song = song;
      this.f0 = f0?.cents ? f0 : null;
      this.player.setSong(song);
      if (!got?.data.lines) {
        this.phase = 'missing';
        return;
      }
      this.adopt(got.data, got.tag, conflicts);
      const d = readDraft(this.id);
      if (d) {
        if (d.base === this.base) this.restore(d);
        else this.stale = d;
      }
      this.line = this.doc.lines[0]?.id ?? null;
      this.frame();
      this.phase = 'ready';
      if (this.pending.length) this.panel = 'conflicts';
      if (f0?.rms_db?.length) this.peaks = { rms: fromRms(f0.rms_db, f0.hop_ms) };
      void this.wave(song.stems.lead ? 'lead' : song.stems.vocals ? 'vocals' : 'original');
      api
        .imports()
        .then((l) => {
          const j = l.find(
            (x) =>
              x.song_id === this.id &&
              [
                'queued',
                'running',
                'waiting_for_gpu',
                'waiting_for_host',
                'waiting_for_models',
                'downloading_model',
              ].includes(x.state),
          );
          if (j && !this.dead) this.track(j);
        })
        .catch(() => {});
    } catch (e) {
      if (this.dead) return;
      this.error = e instanceof ApiFail ? e.code : 'internal';
      this.phase = 'failed';
    }
  }
  /** Start from the server version and clear the undo history. */
  private adopt(chart: Chart, tag: string | null, conflicts: readonly LyricConflict[]) {
    this.base = fingerprint(chart);
    this.version = chart.version;
    this.savedConflicts = conflicts;
    this.doc = fromChart(chart, conflicts);
    this.saved = this.doc;
    this.history = new History<Doc, Sel>(this.doc);
    this.labels();
  }
  private restore(d: Draft) {
    this.push(t('editor.op.restore'), fromChart(d.chart, d.conflicts));
    toast(t('editor.draft_restored'), 'info', {
      label: t('editor.discard'),
      run: () => this.discard(),
    });
  }
  useStale(keep: boolean) {
    const d = this.stale;
    this.stale = null;
    if (d && keep) this.restore(d);
    else dropDraft(this.id);
  }
  discard() {
    this.push(t('editor.op.discard'), this.saved);
    clearTimeout(this.draftTimer);
    dropDraft(this.id);
  }
  async wave(stem: string) {
    const song = this.song;
    if (!song || this.peaks[stem] || !song.stems[stem]) return;
    this.peaksBusy = true;
    try {
      const p = await loadPeaks(song, stem, this.abort.signal);
      if (p && !this.dead) this.peaks = { ...this.peaks, [stem === 'vocals' ? 'lead' : stem]: p };
    } catch {
      /* Keep the waveform drawn from volume. */
    }
    this.peaksBusy = false;
  }
  /**
   * Initial view: 12 seconds from the start of the first line, with a pitch range covering most
   * notes.
   */
  private frame() {
    const m = this.doc.notes.map((n) => n.midi).sort((a, b) => a - b),
      hi = m[Math.floor(m.length * 0.99)] ?? 72,
      first = (this.doc.lines[0]?.start_ms ?? 0) + this.doc.offset_ms;
    this.view = fit(
      { ...this.view, scale: this.width / 12000, t0: Math.max(0, first - 700), m1: hi + 3.5 },
      this.width,
      this.duration,
    );
    this.player.seek(Math.max(0, first));
  }

  // ── Changes and undo ──
  private sel = (): Sel => ({ line: this.line, toks: this.toks, notes: this.notes });
  private labels() {
    this.undoLabel = this.history.undoLabel;
    this.redoLabel = this.history.redoLabel;
  }
  private push(label: string, doc: Doc, key?: string) {
    const ok = this.history.push(label, doc, { key, meta: this.sel() });
    this.doc = this.history.present;
    this.labels();
    if (ok) this.changed();
    return ok;
  }
  run(label: string, doc: Doc, key?: string): boolean {
    this.dragging = false;
    return this.push(label, untimed(this.history.present) ? flatten(doc) : doc, key);
  }
  /** While dragging: update only the screen, without recording. */
  preview(doc: Doc) {
    this.dragging = true;
    this.doc = doc;
  }
  cancel() {
    this.dragging = false;
    this.doc = this.history.present;
  }
  get committed() {
    return this.history.present;
  }
  undo() {
    if (this.dragging || this.tap) return;
    const c = this.history.undo();
    if (!c) return;
    this.doc = c.before;
    if (c.meta) {
      this.line = c.meta.line;
      this.toks = c.meta.toks;
      this.notes = c.meta.notes;
    }
    this.after();
  }
  redo() {
    if (this.dragging || this.tap) return;
    const c = this.history.redo();
    if (!c) return;
    this.doc = c.after;
    this.after();
  }
  private after() {
    this.labels();
    this.prune();
    this.changed();
  }
  /** Drop selections that no longer exist. */
  prune() {
    if (this.line && !this.doc.lines.some((l) => l.id === this.line)) {
      this.line = null;
      this.toks = NONE;
    }
    if (this.toks.size) {
      const have = new Set(this.current?.tokens.map((x) => x.id)),
        left = [...this.toks].filter((x) => have.has(x));
      if (left.length !== this.toks.size) this.toks = new Set(left);
    }
    if (this.notes.size) {
      const have = new Set(this.doc.notes.map((n) => n.id)),
        left = [...this.notes].filter((x) => have.has(x));
      if (left.length !== this.notes.size) this.notes = new Set(left);
    }
  }
  private changed() {
    this.prune();
    clearTimeout(this.draftTimer);
    this.draftTimer = setTimeout(() => this.keep(), 700);
  }
  /** Write unsaved changes to this device. */
  keep() {
    clearTimeout(this.draftTimer);
    if (this.phase !== 'ready' || this.stale) return;
    const doc = this.history.present;
    if (doc === this.saved) {
      dropDraft(this.id);
      return;
    }
    if (
      !writeDraft(this.id, {
        base: this.base,
        chart: toChart(doc, this.id, this.version),
        conflicts: [...doc.conflicts],
      }) &&
      !this.warned
    ) {
      this.warned = true;
      toast(t('editor.draft_full'), 'bad');
    }
  }

  // ── Selection and view ──
  pickLine(id: string | null, reveal = true) {
    this.line = id;
    this.toks = NONE;
    this.notes = NONE;
    if (reveal) this.reveal();
  }
  pickToken(line: string, tok: number, add = false) {
    const s = new Set(add && this.line === line ? this.toks : []);
    if (add && s.has(tok)) s.delete(tok);
    else s.add(tok);
    this.line = line;
    this.toks = s;
    if (!add) this.notes = NONE;
  }
  /** Extend the current selection to this word. */
  extend(tok: number) {
    const T = this.current?.tokens ?? [],
      at = T.flatMap((x, i) => (this.toks.has(x.id) ? [i] : [])),
      i = T.findIndex((x) => x.id === tok);
    if (i >= 0 && at.length)
      this.toks = new Set(
        T.slice(Math.min(i, at[0]), Math.max(i, at.at(-1)!) + 1).map((x) => x.id),
      );
  }
  pickNotes(ids: Iterable<number>, add = false) {
    const s = new Set(add ? this.notes : []);
    for (const i of ids)
      if (add && s.has(i)) s.delete(i);
      else s.add(i);
    this.notes = s;
    if (!add) this.toks = NONE;
    const n = s.size ? this.doc.notes.find((x) => s.has(x.id)) : undefined;
    if (n?.line) this.line = n.line;
  }
  clear() {
    this.toks = NONE;
    this.notes = NONE;
    this.range = null;
  }
  setView(v: View) {
    this.view = fit(v, this.width, this.duration);
  }
  zoom(k: number, x = this.width / 2) {
    this.view = zoomAt(this.view, x, k, this.width, this.duration);
  }
  /** Time range of the current selection (original song time). */
  span(): { a: number; b: number } | null {
    const o = this.doc.offset_ms,
      over = (l: readonly { start_ms: number; end_ms: number }[]) =>
        l.length
          ? {
              a: Math.max(0, Math.min(...l.map((x) => x.start_ms)) + o),
              b: Math.max(...l.map((x) => x.end_ms)) + o,
            }
          : null;
    if (this.range) return this.range;
    if (this.notes.size) return over(this.doc.notes.filter((n) => this.notes.has(n.id)));
    if (this.toks.size && this.current)
      return over(this.current.tokens.filter((x) => this.toks.has(x.id)));
    return this.current ? over([this.current]) : null;
  }
  fitSelection() {
    const s = this.span();
    if (s) this.view = show(this.view, s.a, s.b, this.width, this.duration);
  }
  /** Scroll to the selection when it is out of view. */
  reveal(at?: number) {
    const s = at === undefined ? this.span() : { a: at, b: at };
    if (!s) return;
    const w = this.width / this.view.scale,
      { t0 } = this.view;
    if (s.a < t0 + w * 0.02 || s.b > t0 + w * 0.98)
      this.setView({ ...this.view, t0: s.b - s.a > w * 0.9 ? s.a - w * 0.05 : s.a - w * 0.12 });
  }
  playSelection() {
    const s = this.span();
    if (this.player.playing) {
      this.player.pause();
      return;
    }
    if (s) void this.player.play({ ...s, loop: this.looping });
    else void this.player.play();
  }
  looping = $state(false);
  // ── Playing notes only ──
  /** Playing the notes with guide tones, without music. */
  humming = $state(false);
  private hum = 0;
  private humTurn = 0;
  private hushNotes = () => this.stopNotes();
  /**
   * Play the selected notes, or this line when nothing is selected, or from the playback position
   * when there is neither. Edits made while listening take effect immediately. Press again to stop.
   */
  async playNotes() {
    if (this.humming) {
      this.stopNotes();
      return;
    }
    const s = this.span(),
      all = this.doc.notes,
      pick = heard(this.doc, this.notes, s);
    if (!all.length) return;
    const ids = new Set((pick.length ? pick : all).map((n) => n.id)),
      o = this.doc.offset_ms;
    let from = pick.length ? pick[0].start_ms + o : this.player.now(),
      to = Math.max(...(pick.length ? pick : all).map((n) => n.end_ms)) + o;
    if (from >= to - 50) from = 0;
    if (this.player.playing) this.player.pause();
    if (!quiet.ask(this.hushNotes)) return;
    this.humming = true;
    if (pick.length) this.reveal();
    const turn = ++this.humTurn;
    await this.synth.wake();
    if (!this.humming || turn !== this.humTurn || this.dead) return;
    // Start slightly early so the first note is not lost.
    let at = from - 60,
      last = performance.now(),
      mark = -1,
      seen: Doc | null = null,
      list: Doc['notes'] = [];
    const now = () => {
        const n = performance.now();
        at += (n - last) * this.player.rate;
        last = n;
        return at;
      },
      notes = () => {
        if (seen !== this.doc) {
          seen = this.doc;
          list = seen.notes.filter((n) => ids.has(n.id));
        }
        return { list, offset: this.doc.offset_ms };
      };
    const frame = () => {
      if (!this.humming) return;
      const t = now(),
        moved = mark >= 0 && this.player.now() !== mark;
      if (moved || this.player.playing || (t >= to && !this.looping)) {
        this.stopNotes();
        if (!moved && !this.player.playing) this.player.seek(from);
        return;
      }
      if (t >= to) at = from - 60;
      this.player.seek(at);
      mark = this.player.now();
      this.hum = requestAnimationFrame(frame);
    };
    this.synth.start(notes, now, () => this.player.rate);
    frame();
  }
  stopNotes() {
    if (!this.humming) return;
    this.humming = false;
    cancelAnimationFrame(this.hum);
    this.synth.stop();
    quiet.done(this.hushNotes);
  }
  playRange(a: number, b: number) {
    void this.player.play({ a: Math.max(0, a), b, loop: false });
  }
  playLine(l: ELine) {
    const o = this.doc.offset_ms;
    this.playRange(l.start_ms + o - 120, l.end_ms + o + 120);
  }
  setSnap(m: SnapMode) {
    this.snap = m;
    pref('snap', m);
  }
  setWithNotes(on: boolean) {
    this.withNotes = on;
    pref('with', on ? '1' : '0');
  }

  // ── Tap timing ──
  startTap() {
    const plain = this.untimed,
      l = plain ? this.doc.lines[0] : (this.current ?? this.doc.lines[0]);
    if (!l) return;
    this.line = l.id;
    this.toks = NONE;
    this.notes = NONE;
    this.tap = new TapSession(this.doc, l.id, this.doc.offset_ms, this.tapLatency, plain);
    this.tapCount = 0;
    this.player.pause();
    this.player.seek(Math.max(0, l.start_ms + this.doc.offset_ms - 2500));
    void this.player.play();
  }
  private timed(s: TapSession) {
    const d = this.history.present,
      r = s.result();
    return untimed(d) ? (r.length ? layOut(d, this.duration, r) : d) : applyTaps(d, r);
  }
  private tapped() {
    const s = this.tap;
    if (!s) return;
    this.tapCount = s.index;
    this.preview(this.timed(s));
    if (s.active) {
      this.line = s.active.line;
      this.toks = new Set([s.active.tok]);
    }
  }
  tapDown() {
    if (this.tap?.press(this.player.now())) {
      this.tapped();
      if (this.tap.done) setTimeout(() => this.endTap(true), 700);
    }
  }
  tapUp() {
    if (this.tap) {
      this.tap.release(this.player.now());
      this.tapped();
    }
  }
  tapBack() {
    const s = this.tap;
    if (!s || !s.index) return;
    const at = s.back(1);
    this.player.seek(at);
    this.tapped();
    if (!this.player.playing) void this.player.play();
  }
  endTap(apply: boolean) {
    const s = this.tap;
    if (!s) return;
    this.tap = null;
    this.player.pause();
    if (apply && s.index) {
      this.dragging = false;
      this.push(t('editor.op.tap'), this.timed(s));
    } else this.cancel();
  }
  setLatency(ms: number) {
    this.tapLatency = ms;
    pref('latency', String(ms));
  }

  // ── Saving ──
  async save(force = false): Promise<boolean> {
    if (this.saving || !this.song || this.tap) return false;
    if (!this.dirty) return true;
    this.saving = true;
    const doc = this.history.present;
    try {
      // A forced overwrite applies only to the version shown in the dialog; if someone saves again
      // after that, ask again.
      const seen = force ? this.clash : null;
      let now = seen ? { data: seen.chart, tag: seen.tag } : await api.chartAt(this.id);
      if (!seen && fingerprint(now.data) !== this.base) {
        this.conflict(now);
        return false;
      }
      // Report the conflict choices first (the server rewrites that line), and only then overwrite
      // with the editor's full content.
      const before = new Map(this.savedConflicts.map((c) => [c.id, c])),
        todo = doc.conflicts.filter((c) => {
          const o = before.get(c.id);
          return c.resolved && o && (!o.resolved || o.use_heard !== c.use_heard);
        });
      let tag = now.tag;
      for (const c of todo) {
        const r = await api.resolveConflict(this.id, c.id, c.use_heard, tag).catch((e) => {
          if (e instanceof ApiFail && e.code === 'not_found') return null;
          throw e;
        });
        if (r) tag = r.tag;
      }
      if (todo.length) {
        now = await api.chartAt(this.id);
        if (tag && !same(now.tag, tag)) {
          this.conflict(now);
          return false;
        }
        this.base = fingerprint(now.data);
        this.savedConflicts = doc.conflicts;
      }
      const { data: res } = await api.saveChart(
        this.id,
        toChart(doc, this.id, now.data.version),
        now.tag,
      );
      this.base = fingerprint(res);
      this.version = res.version;
      this.savedConflicts = doc.conflicts;
      this.saved = doc;
      this.savedAt = Date.now();
      this.clash = null;
      this.history.seal();
      if (this.history.present === doc) dropDraft(this.id);
      else this.keep();
      return true;
    } catch (e) {
      if (e instanceof ApiFail && e.code === 'conflict') {
        const c = await api.chartAt(this.id).catch(() => null);
        if (c) {
          this.conflict(c);
          return false;
        }
      }
      this.keep();
      toast(t(`error.${e instanceof ApiFail ? e.code : 'internal'}`), 'bad');
      return false;
    } finally {
      this.saving = false;
    }
  }
  private conflict(now: Tagged<Chart>, again?: Clash['again']) {
    this.clash = {
      chart: now.data,
      tag: now.tag,
      again,
      ...difference(this.history.present, fromChart(now.data)),
    };
  }
  /** Use your own content anyway: save, or continue the lyric replacement in progress. */
  async takeMine() {
    const c = this.clash;
    if (!c?.again) {
      await this.save(true);
      return;
    }
    this.clash = null;
    await c.again();
  }
  /** Switch to the other person's version; your own content can still be recovered with undo. */
  async takeTheirs() {
    const c = this.clash;
    if (!c) return;
    if (this.phase === 'missing') {
      this.clash = null;
      await this.load();
      return;
    }
    const conflicts = await api.conflicts(this.id).catch(() => this.savedConflicts);
    this.clash = null;
    this.replace(c.chart, c.tag, conflicts, t('editor.op.theirs'));
  }
  private replace(
    chart: Chart,
    tag: string | null,
    conflicts: readonly LyricConflict[],
    label: string,
  ) {
    const doc = fromChart(chart, conflicts);
    this.base = fingerprint(chart);
    this.version = chart.version;
    this.savedConflicts = conflicts;
    this.saved = doc;
    this.dragging = false;
    this.push(label, doc);
    this.line ??= doc.lines[0]?.id ?? null;
  }

  // ── Songs being processed ──
  /** Track realignment progress and load the new chart when done. */
  track(job: ImportJob) {
    this.job = job;
    clearTimeout(this.poll);
    const next = async () => {
      let j: ImportJob;
      try {
        j = await get<ImportJob>(`/imports/${job.id}`);
      } catch (e) {
        if (this.dead) return;
        if (e instanceof ApiFail && !e.retryable) {
          this.job = null;
          toast(t(`error.${e.code}`), 'bad');
          return;
        }
        this.poll = setTimeout(next, 3000);
        return;
      }
      if (this.dead) return;
      this.job = j;
      if (j.state === 'done') {
        try {
          const [now, conflicts, song] = await Promise.all([
            api.chartAt(this.id),
            api.conflicts(this.id).catch(() => []),
            api.song(this.id),
          ]);
          this.song = song;
          if (this.phase === 'missing') {
            await this.load();
          } else this.replace(now.data, now.tag, conflicts, t('editor.op.source'));
          this.job = null;
          toast(t('editor.source.done'));
          this.panel = this.pending.length ? 'conflicts' : 'lyrics';
        } catch {
          this.poll = setTimeout(next, 3000);
        }
      } else if (j.state === 'failed' || j.state === 'cancelled') {
        this.job = null;
        if (j.state === 'failed') toast(t(`error.${j.error?.code ?? 'internal'}`), 'bad');
      } else this.poll = setTimeout(next, 1200);
    };
    this.poll = setTimeout(next, 800);
  }
  dispose() {
    this.dead = true;
    this.stopNotes();
    if (this.tap) {
      this.tap = null;
      this.cancel();
    }
    this.keep();
    if (this.phase === 'ready' && this.history.present !== this.saved)
      toast(t('editor.draft_kept'));
    clearTimeout(this.poll);
    this.abort.abort();
    this.player.dispose();
    this.synth.dispose();
  }
}
