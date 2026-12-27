import type { Lang } from '@/lib/api';
import { t } from '@/lib/i18n';
export const LANGS: Lang[] = ['zh', 'yue', 'nan', 'ja', 'en', 'ko', 'other'];
export type Platform = 'youtube' | 'bilibili' | 'other';
/** 從任何文字中取出網址。手機分享的內容常是「標題 + 網址」。 */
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
/** 'list'：播放清單、頻道或收藏夾，要先展開；'one'：清單中的單一影片。 */
export function listKind(url: string): 'list' | 'one' | null {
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
/** 影片網址帶有播放清單時，取出清單本身的網址。YouTube 自動產生的合輯（RD 開頭）每次不同，不能展開。 */
export function listOf(url: string): string | null {
  if (platformOf(url) !== 'youtube' || !URL.canParse(url)) return null;
  const l = new URL(url).searchParams.get('list');
  return l && !/^(RD|WL$|LL$)/.test(l)
    ? `https://www.youtube.com/playlist?list=${encodeURIComponent(l)}`
    : null;
}
/** 較慢的平台到達時插入第五列之後，正在看的前幾列不會移動。 */
export function merge<T>(first: T[], later: T[], keep = 4): T[] {
  return [...first.slice(0, keep), ...interleave(later, first.slice(keep))];
}
/** 兩個平台的結果交錯排列，保留各自的順序。 */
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
/** 匯出的歌曲檔。 */
export const isArchive = (name: string) => split(name).ext === 'kara';
export type Named = { name: string; path?: string };
/** 挑出媒體檔，並配上同資料夾同檔名的歌詞檔。 */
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
/** 「歌手 - 歌名」以外的檔名整個當作歌名。只用來顯示與預填。 */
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
/** 檔名看不出是哪首歌：只有通用詞、數字，或隨機字串。規則見 docs/CONTRACTS.md「Files without song information」。 */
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
/** 總長度，例如「3 小時 25 分」。 */
export function span(ms: number): string {
  const m = Math.max(1, Math.round(ms / 60_000)),
    h = Math.floor(m / 60);
  return h ? t('import.span_h', { h, m: m % 60 }) : t('import.span_m', { m });
}
/** 毫秒 → 剩餘時間的數值與單位。 */
export const eta = (ms: number) =>
  ms >= 5_400_000
    ? { unit: 'hour' as const, n: Math.round(ms / 1_800_000) / 2 }
    : ms >= 90_000
      ? { unit: 'min' as const, n: Math.round(ms / 60_000) }
      : { unit: 'sec' as const, n: Math.max(5, Math.ceil(ms / 5000) * 5) };
/** 是不是比 `minutes` 分鐘長。和 kara-core 的 `longer_than` 相同，留兩秒給網站的進位。 */
export const longerThan = (ms: number | null | undefined, minutes: number) =>
  !!ms && ms > minutes * 60_000 + 2000;
