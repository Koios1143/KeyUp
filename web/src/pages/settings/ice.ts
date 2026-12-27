import type { IceServer } from '@/lib/api';
import { splitUrls, validUrls } from '@/lib/rtc/ice';

/** 畫面上的一列。位址以空格分開。 */
export type IceRow = { urls: string; username: string; credential: string };
export type IceProblem = 'bad' | 'need' | null;
export const MAX_ICE = 10;
export const toRows = (list: IceServer[]): IceRow[] =>
  list.map((s) => ({
    urls: s.urls.join(' '),
    username: s.username ?? '',
    credential: s.credential ?? '',
  }));
export const isTurn = (r: IceRow) => splitUrls(r.urls).some((u) => /^turns?:/i.test(u));
export const blank = (r: IceRow) => !r.urls.trim() && !r.username && !r.credential;
/** 與伺服器 `validate_ice` 相同的規則，先在畫面上指出問題。 */
export function problem(r: IceRow): IceProblem {
  if (blank(r)) return null;
  const u = splitUrls(r.urls);
  if (!u.length || u.length > 10 || !u.every((x) => validUrls(x, 'stun') || validUrls(x, 'turn')))
    return 'bad';
  return isTurn(r) && !(r.username.trim() && r.credential) ? 'need' : null;
}
/** 空白列不儲存；STUN 不需要帳號密碼。 */
export const fromRows = (rows: IceRow[]): IceServer[] =>
  rows
    .filter((r) => !blank(r))
    .map((r) =>
      isTurn(r)
        ? { urls: splitUrls(r.urls), username: r.username.trim(), credential: r.credential }
        : { urls: splitUrls(r.urls), username: null, credential: null },
    );
