import {
  api,
  ApiFail,
  type ConfirmRequest,
  type Doubt,
  type ImportJob,
  type Lang,
  type LyricCandidate,
  type LyricSearch,
  type LyricSearchResult,
  type SongReview,
} from '@/lib/api';
import { t } from '@/lib/i18n';
import { toast } from '@/lib/state/toast.svelte';
import { lyricsTooBig } from '@/lib/ui/lyrics';
import { reviews } from './reviews.svelte';
import { codeText, imports } from './store.svelte';

/** The first few lines of pasted lyrics with time tags removed. */
export const firstLines = (text: string, n = 6) =>
  text
    .split(/\r?\n/)
    .map((l) => l.replace(/\[[^\]]*\]|<[^>]*>/g, '').trim())
    .filter(Boolean)
    .slice(0, n);
/** Time of the first LRC line; null for plain text. */
export function firstTime(text: string): number | null {
  for (const l of text.split(/\r?\n/)) {
    const m = /^\s*\[(\d+):(\d+(?:[.:]\d+)?)\]\s*\S/.exec(l);
    if (m) return Math.round((Number(m[1]) * 60 + Number(m[2].replace(':', '.'))) * 1000);
  }
  return null;
}

/** What is being checked: a song being imported, or a library song with "wrong lyrics". */
export type Subject = Pick<ImportJob, 'id' | 'song_id' | 'mode' | 'thumbnail' | 'host'> & {
  review?: SongReview | null;
  /** How to search lyrics; uses the import job's when absent */
  find?: (b: LyricSearch) => Promise<LyricSearchResult>;
};

/**
 * Changes not yet sent. Unchanged fields are null and follow server updates; kept after collapsing
 * or switching songs.
 */
export class Edit {
  title = $state<string | null>(null);
  artist = $state<string | null>(null);
  /** No artist filled in, and definitely unknown */
  unknown = $state(false);
  lang = $state<Lang | null>(null);
  /** The replacement lyrics */
  candidate = $state.raw<LyricCandidate | null>(null);
  text = $state('');
  panel = $state<'search' | 'paste' | null>(null);
  query = $state<string | null>(null);
  found = $state.raw<LyricSearchResult | null>(null);
  searching = $state(false);
  /** Title and artist last used to search */
  names = $state('');
  busy = $state(false);
}
const edits = new Map<string, Edit>();
export function editOf(id: string): Edit {
  let e = edits.get(id);
  if (!e) edits.set(id, (e = new Edit()));
  return e;
}
/** Changes already sent or no longer needed. */
export const forget = (id: string) => void edits.delete(id);
export const namesOf = (r: SongReview, e: Edit) =>
  [e.title ?? r.title, e.artist ?? r.artist]
    .map((x) => x.trim())
    .filter(Boolean)
    .join(' ');
export const renamed = (r: SongReview, e: Edit) =>
  (e.title ?? r.title).trim() !== r.title || (e.artist ?? r.artist).trim() !== r.artist;
export const relyriced = (e: Edit) => !!e.candidate || !!e.text.trim();

/** Send only the changed fields; empty content means everything is correct. */
export function bodyOf(r: SongReview, e: Edit): Partial<ConfirmRequest> {
  const title = e.title?.trim(),
    artist = e.artist?.trim();
  return {
    ...(title && title !== r.title ? { title } : {}),
    ...(artist !== undefined && artist !== r.artist
      ? { artist }
      : e.unknown && !(artist ?? r.artist)
        ? { artist: '' }
        : {}),
    ...(e.lang && e.lang !== r.lang ? { lang: e.lang } : {}),
    ...(e.text.trim()
      ? { lyrics: e.text.trim() }
      : e.candidate
        ? { candidate: { origin: e.candidate.origin, external_id: e.candidate.external_id } }
        : {}),
  };
}
const ABOUT: Record<Doubt, 'title' | 'artist' | 'lang' | 'lyrics'> = {
  lang_unsure: 'lang',
  title_unsure: 'title',
  artist_unsure: 'artist',
  no_lyrics: 'lyrics',
  no_voice: 'lyrics',
  length_differs: 'lyrics',
  low_match: 'lyrics',
  other_version: 'lyrics',
  changed_after_confirm: 'lyrics',
};
/**
 * Doubts to explain next to a field. No longer mentioned for fields the user has already changed.
 */
export const doubtsOn = (r: SongReview, e: Edit, field: 'title' | 'artist' | 'lyrics') =>
  (field === 'title' ? e.title !== null : field === 'artist' ? e.artist !== null : relyriced(e))
    ? []
    : r.doubts.filter((d) => ABOUT[d] === field);
/** An uncertain language affects transcription and readings, so remind if none has been chosen. */
export const langUnsure = (r: SongReview, e: Edit) =>
  e.lang === null &&
  !r.doubts.includes('no_voice') &&
  (r.lang === 'unknown' || r.doubts.includes('lang_unsure'));
/**
 * One-line summary when collapsed; merged into one sentence when both title and artist are
 * uncertain.
 */
export function brief(r: SongReview, e: Edit): string {
  if (!(e.title ?? r.title).trim()) return t('import.review.short.need_title');
  if (needsArtist(r, e)) return t('import.review.short.need_artist');
  const n = [...doubtsOn(r, e, 'title'), ...doubtsOn(r, e, 'artist')],
    l = doubtsOn(r, e, 'lyrics');
  return [
    ...(n.length > 1
      ? [t('import.review.short.names')]
      : n.map((d) => t(`import.review.short.${d as 'title_unsure' | 'artist_unsure'}`))),
    ...(langUnsure(r, e) ? [t('import.review.short.lang_unsure')] : []),
    ...l.map((d) =>
      d === 'changed_after_confirm'
        ? t('import.review.short.changed_after_confirm')
        : t(`import.review.doubt.${d}`),
    ),
  ].join(t('common.sep.comma'));
}
/** Already in the library; only after listening was it found that the lyrics may be wrong. */
export const inLibrary = (r: SongReview) => r.doubts.includes('changed_after_confirm');
/** With the artist blank, "Unknown artist" must be chosen explicitly. */
export const needsArtist = (r: SongReview, e: Edit) => !(e.artist ?? r.artist).trim() && !e.unknown;
/**
 * Can be sent: has a title, the artist is filled in or definitely unknown, and pasted lyrics are
 * not too long.
 */
export const sendable = (r: SongReview, e: Edit) =>
  !!(e.title ?? r.title).trim() && !needsArtist(r, e) && !lyricsTooBig(e.text);

/** When a finished song has to rerun steps, the server switches to a new job. */
const settle = (id: string, j: ImportJob) => {
  edits.delete(id);
  if (j.id !== id) imports.forget(id);
  imports.put(j);
};
export async function confirm(j: ImportJob): Promise<boolean> {
  const e = editOf(j.id),
    r = j.review;
  if (!r || e.busy || !sendable(r, e)) return false;
  e.busy = true;
  try {
    const n = await api.confirmImport(j.id, bodyOf(r, e));
    settle(j.id, n);
    toast(t(inLibrary(r) ? 'import.review.checked' : 'import.review.added', { title: n.title }));
    return true;
  } catch (x) {
    toast(codeText(x), 'bad');
    return false;
  } finally {
    e.busy = false;
  }
}
/**
 * Confirm several at once. Changed songs are sent with their changes; the rest are combined into
 * one request.
 */
export async function confirmMany(list: ImportJob[]): Promise<void> {
  list = list.filter((j) => j.review && sendable(j.review, editOf(j.id)));
  const own = list.filter((j) => j.review && Object.keys(bodyOf(j.review, editOf(j.id))).length),
    rest = list.filter((j) => !own.includes(j));
  let n = 0,
    error: string | null = null;
  for (const j of own) {
    try {
      settle(j.id, await api.confirmImport(j.id, bodyOf(j.review!, editOf(j.id))));
      n++;
    } catch (x) {
      error = codeText(x);
    }
  }
  if (rest.length)
    try {
      for (const r of await api.confirmImports(rest.map((j) => j.id))) {
        if (r.job) {
          settle(r.id, r.job);
          n++;
        } else if (r.error) error = t(`error.${r.error.code}`);
      }
    } catch (x) {
      error = codeText(x);
    }
  if (n) toast(t('import.review.added_n', { n }));
  if (error) toast(error, 'bad');
}
/** Stop processing and delete. */
export async function discard(j: ImportJob): Promise<boolean> {
  try {
    await api.cancelImport(j.id);
    edits.delete(j.id);
    reviews.put({ ...j, review: null });
    void imports.load();
    return true;
  } catch (x) {
    toast(
      x instanceof ApiFail && x.code === 'conflict'
        ? t('import.review.in_use', { title: editOf(j.id).title ?? (j.review?.title || j.title) })
        : codeText(x),
      'bad',
    );
    return false;
  }
}
/**
 * `names`: search with the title and artist currently filled in; otherwise use the keywords as is.
 */
export async function search(j: Subject, names = false): Promise<void> {
  const e = editOf(j.id),
    r = j.review;
  if (!r || e.searching) return;
  const q = (e.query ?? r.query).trim();
  if (names ? !namesOf(r, e) : !q) return;
  e.searching = true;
  e.panel = 'search';
  if (names) {
    e.query = namesOf(r, e);
    e.names = namesOf(r, e);
  }
  try {
    e.found = await (j.find ?? ((b) => api.searchLyrics(j.id, b)))(
      names
        ? { title: (e.title ?? r.title).trim(), artist: (e.artist ?? r.artist).trim() }
        : { query: q },
    );
  } catch (x) {
    if (!(x instanceof ApiFail && x.code === 'cancelled')) toast(codeText(x), 'bad');
  } finally {
    e.searching = false;
  }
}
