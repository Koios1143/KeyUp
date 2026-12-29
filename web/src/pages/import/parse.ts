import type { Lang } from '@/lib/api';
import { t } from '@/lib/i18n';
export const LANGS: Lang[] = ['zh', 'yue', 'nan', 'ja', 'en', 'ko', 'other'];
export type Platform = 'youtube' | 'bilibili' | 'other';
/** Extract URLs from any text. Content shared from phones is often "title + URL". */
export function urls(text: string): string[] {
  const out = new Map<string, string>();
  for (const m of text.matchAll(/https?:\/\/[^\s<>"'「」『』【】（），。、]+/gi)) {
    const u = m[0].replace(/[).,;!?\]]+$/, '');
    if (URL.canParse(u)) out.set(u, u);
  }
  if (!out.size) {
    const bare = text.trim();
    if (/^(www\.|m\.)?(youtube\.com|youtu\.be|bilibili\.com|b23\.tv)\/\S+$/i.test(bare))
      return [`https://${bare}`];
    if (/^BV[0-9A-Za-z]{10}$/.test(bare)) return [`https://www.bilibili.com/video/${bare}`];
  }
  return [...out.values()];
}
export function platformOf(url: string): Platform {
  let h = '';
  try {
    h = new URL(url).hostname;
  } catch {
    return 'other';
  }
  return /(^|\.)(youtube\.com|youtu\.be|youtube-nocookie\.com)$/.test(h)
    ? 'youtube'
    : /(^|\.)(bilibili\.com|b23\.tv)$/.test(h)
      ? 'bilibili'
      : 'other';
}
/** The music server in the address of a song, album or playlist on it. */
export const serverOf = (url: string): string | null =>
  /^library:\/\/([0-9a-f]{12})\//.exec(url)?.[1] ?? null;
/**
 * 'list': a playlist, channel or favorites folder, which must be expanded first; 'one': a single
 * video within a list.
 */
export function listKind(url: string): 'list' | 'one' | null {
  if (serverOf(url)) return /^library:\/\/\w+\/(album|playlist)\//.test(url) ? 'list' : null;
  const p = platformOf(url),
    u = URL.canParse(url) ? new URL(url) : null;
  if (!u || p === 'other') return null;
  const path = u.pathname;
  if (p === 'youtube') {
    const video =
      u.searchParams.has('v') ||
      (/(^|\.)youtu\.be$/.test(u.hostname) && path.length > 1) ||
      /^\/(shorts|live|embed)\//.test(path);
    return video
      ? u.searchParams.has('list')
        ? 'one'
        : null
      : /^\/(playlist|@|channel\/|c\/|user\/)/.test(path)
        ? 'list'
        : null;
  }
  return /^space\./.test(u.hostname) || /^\/(medialist|list|cheese|bangumi\/media)\//.test(path)
    ? 'list'
    : null;
}
/**
 * When a video URL carries a playlist, extract the URL of the list itself. YouTube's auto-generated
 * mixes (starting with RD) differ every time and cannot be expanded.
 */
export function listOf(url: string): string | null {
  if (platformOf(url) !== 'youtube' || !URL.canParse(url)) return null;
  const l = new URL(url).searchParams.get('list');
  return l && !/^(RD|WL$|LL$)/.test(l)
    ? `https://www.youtube.com/playlist?list=${encodeURIComponent(l)}`
    : null;
}
/**
 * When the slower platform arrives, insert after the fifth row so the first rows being viewed do
 * not move.
 */
export function merge<T>(first: T[], later: T[], keep = 4): T[] {
  return [...first.slice(0, keep), ...interleave(later, first.slice(keep))];
}
/** Interleave results from the two platforms, keeping each one's order. */
export function interleave<T>(a: T[], b: T[]): T[] {
  const out: T[] = [];
  for (let i = 0; i < Math.max(a.length, b.length); i++) {
    if (i < a.length) out.push(a[i]);
    if (i < b.length) out.push(b[i]);
  }
  return out;
}

const MEDIA = new Set([
    'mp3',
    'flac',
    'wav',
    'm4a',
    'aac',
    'ogg',
    'opus',
    'wma',
    'aiff',
    'aif',
    'ape',
    'alac',
    'mp4',
    'mkv',
    'webm',
    'mov',
    'avi',
    'm4v',
    'ts',
    'flv',
    'mka',
    'weba',
  ]),
  LYRICS = ['lrc', 'txt'];
const split = (n: string) => {
  const i = n.lastIndexOf('.');
  return i > 0 ? { stem: n.slice(0, i), ext: n.slice(i + 1).toLowerCase() } : { stem: n, ext: '' };
};
export const ACCEPT = [...MEDIA, 'kara'].map((e) => `.${e}`).join(',');
/** Exported song file. */
export const isArchive = (name: string) => split(name).ext === 'kara';
export type Named = { name: string; path?: string };
/** Pick the media files and pair them with lyric files of the same name in the same folder. */
export function pair<T extends Named>(
  files: T[],
): { items: { file: T; lyrics?: T }[]; skipped: number } {
  const dir = (f: T) => (f.path ?? '').replace(/[^/]*$/, ''),
    key = (f: T) => `${dir(f)}${split(f.name).stem}`.toLowerCase();
  const text = new Map<string, T>();
  for (const ext of LYRICS)
    for (const f of files) if (split(f.name).ext === ext && !text.has(key(f))) text.set(key(f), f);
  const media = files.filter((f) => MEDIA.has(split(f.name).ext)),
    used = new Set<T>();
  const items = media.map((file) => {
    const lyrics = text.get(key(file));
    if (lyrics) used.add(lyrics);
    return { file, lyrics };
  });
  return { items, skipped: files.length - media.length - used.size };
}
/**
 * File names other than "Artist - Title" are used whole as the title. Only for display and
 * prefilling.
 */
export function guess(name: string): { title: string; artist: string } {
  const s = split(name)
      .stem.replace(/_/g, ' ')
      .replace(/^\d{1,3}[.\s-]+(?=\S)/, '')
      .trim(),
    m = /^(.+?)\s+[-–—]\s+(.+)$/.exec(s);
  return m ? { artist: m[1].trim(), title: m[2].trim() } : { title: s, artist: '' };
}
const EMPTY = new Set(
  'audio track untitled unknown new recording record rec voice memo sound music song video movie clip file output download test temp tmp copy img vid mov dsc final mp3 mp4 wav flac 錄音 新錄音 音檔 音訊 音樂 歌曲 歌 未命名 無標題 檔案 影片 下載 音軌 曲目 副本 複製 新增 录音 音频 音乐 未知 無題 録音 トラック'.split(
    ' ',
  ),
);
/**
 * The file name does not reveal the song: only generic words, numbers or random strings. For the
 * rules see docs/CONTRACTS.md "Files without song information".
 */
export function nameless(name: string): boolean {
  const stem = split(name).stem.toLowerCase(),
    words = stem
      .split(/[\s_.()[\]-]+/)
      .map((w) => w.replace(/^\d+|\d+$/g, ''))
      .filter(Boolean);
  if (words.every((w) => EMPTY.has(w))) return true;
  const one = stem.replace(/[\s_.-]/g, '');
  if (/^(.)\1+$/.test(one) || /^(asdf|qwer|zxcv)/.test(one)) return true;
  return (
    !/\s/.test(stem) &&
    /^[a-z0-9]{8,}$/.test(one) &&
    (one.match(/\d/g)?.length ?? 0) >= 3 &&
    /\d[a-z]+\d/.test(one)
  );
}
/** Total length, for example "3 hr 25 min". */
export function span(ms: number): string {
  const m = Math.max(1, Math.round(ms / 60_000)),
    h = Math.floor(m / 60);
  return h ? t('import.span_h', { h, m: m % 60 }) : t('import.span_m', { m });
}
/** Milliseconds to the value and unit of time remaining. */
export const eta = (ms: number) =>
  ms >= 5_400_000
    ? { unit: 'hour' as const, n: Math.round(ms / 1_800_000) / 2 }
    : ms >= 90_000
      ? { unit: 'min' as const, n: Math.round(ms / 60_000) }
      : { unit: 'sec' as const, n: Math.max(5, Math.ceil(ms / 5000) * 5) };
/**
 * Whether it is longer than `minutes` minutes. Same as `longer_than` in kara-core, leaving two
 * seconds for rounding by websites.
 */
export const longerThan = (ms: number | null | undefined, minutes: number) =>
  !!ms && ms > minutes * 60_000 + 2000;
