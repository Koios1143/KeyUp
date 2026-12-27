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

/** 貼上的歌詞去掉時間標記後的前幾行。 */
export const firstLines = (text: string, n = 6) =>
  text
    .split(/\r?\n/)
    .map((l) => l.replace(/\[[^\]]*\]|<[^>]*>/g, '').trim())
    .filter(Boolean)
    .slice(0, n);
/** LRC 第一句的時間；純文字為 null。 */
export function firstTime(text: string): number | null {
  for (const l of text.split(/\r?\n/)) {
    const m = /^\s*\[(\d+):(\d+(?:[.:]\d+)?)\]\s*\S/.exec(l);
    if (m) return Math.round((Number(m[1]) * 60 + Number(m[2].replace(':', '.'))) * 1000);
  }
  return null;
}

/** 核對的對象：匯入中的歌，或歌曲庫裡「歌詞不對」的歌。 */
export type Subject = Pick<ImportJob, 'id' | 'song_id' | 'mode' | 'thumbnail' | 'host'> & {
  review?: SongReview | null;
  /** 搜尋歌詞的方式，沒有時用匯入工作的 */ find?: (b: LyricSearch) => Promise<LyricSearchResult>;
};

/** 還沒送出的修改。沒有改的欄位是 null，會跟著伺服器更新；收合或換一首後仍然保留。 */
export class Edit {
  title = $state<string | null>(null);
  artist = $state<string | null>(null);
  /** 沒有填歌手，而且確定不知道 */ unknown = $state(false);
  lang = $state<Lang | null>(null);
  /** 改用的歌詞 */ candidate = $state.raw<LyricCandidate | null>(null);
  text = $state('');
  panel = $state<'search' | 'paste' | null>(null);
  query = $state<string | null>(null);
  found = $state.raw<LyricSearchResult | null>(null);
  searching = $state(false);
  /** 上次用來搜尋的歌名與歌手 */ names = $state('');
  busy = $state(false);
}
const edits = new Map<string, Edit>();
export function editOf(id: string): Edit {
  let e = edits.get(id);
  if (!e) edits.set(id, (e = new Edit()));
  return e;
}
/** 已經送出或不再需要的修改。 */
export const forget = (id: string) => void edits.delete(id);
export const namesOf = (r: SongReview, e: Edit) =>
  [e.title ?? r.title, e.artist ?? r.artist]
    .map((x) => x.trim())
    .filter(Boolean)
    .join(' ');
export const renamed = (r: SongReview, e: Edit) =>
  (e.title ?? r.title).trim() !== r.title || (e.artist ?? r.artist).trim() !== r.artist;
export const relyriced = (e: Edit) => !!e.candidate || !!e.text.trim();

/** 只送出改過的欄位；空的內容代表全部正確。 */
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
/** 某個欄位旁邊要說明的疑點。使用者已經改過的欄位不再提醒。 */
export const doubtsOn = (r: SongReview, e: Edit, field: 'title' | 'artist' | 'lyrics') =>
  (field === 'title' ? e.title !== null : field === 'artist' ? e.artist !== null : relyriced(e))
    ? []
    : r.doubts.filter((d) => ABOUT[d] === field);
/** 語言不確定會影響聽寫與讀音，沒有選過就提醒。 */
export const langUnsure = (r: SongReview, e: Edit) =>
  e.lang === null &&
  !r.doubts.includes('no_voice') &&
  (r.lang === 'unknown' || r.doubts.includes('lang_unsure'));
/** 收合時的一行說明；歌名與歌手都不確定時合成一句。 */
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
/** 已經在歌曲庫裡，聽過之後才發現歌詞可能不對。 */
export const inLibrary = (r: SongReview) => r.doubts.includes('changed_after_confirm');
/** 歌手空白時要明確選擇「歌手不明」。 */
export const needsArtist = (r: SongReview, e: Edit) => !(e.artist ?? r.artist).trim() && !e.unknown;
/** 可以送出：有歌名、歌手已填或確定不明，而且貼上的歌詞沒有過長。 */
export const sendable = (r: SongReview, e: Edit) =>
  !!(e.title ?? r.title).trim() && !needsArtist(r, e) && !lyricsTooBig(e.text);

/** 處理完成的歌要重跑步驟時，伺服器會改用新的工作。 */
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
/** 一次確認多首。改過的歌要連同修改送出，其他的合成一次。 */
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
/** 停止處理並刪除。 */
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
/** `names`：用目前填的歌名與歌手搜尋；否則原樣使用關鍵字。 */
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
