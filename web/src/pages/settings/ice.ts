import type { IceServer } from '@/lib/api';
import { splitUrls, validUrls } from '@/lib/rtc/ice';

/** One row on the screen. Addresses are separated by spaces. */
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
/** The same rules as the server's `validate_ice`, to point out problems on the screen first. */
export function problem(r: IceRow): IceProblem {
  if (blank(r)) return null;
  const u = splitUrls(r.urls);
  if (!u.length || u.length > 10 || !u.every((x) => validUrls(x, 'stun') || validUrls(x, 'turn')))
    return 'bad';
  return isTurn(r) && !(r.username.trim() && r.credential) ? 'need' : null;
}
/** Empty rows are not saved; STUN needs no username or password. */
export const fromRows = (rows: IceRow[]): IceServer[] =>
  rows
    .filter((r) => !blank(r))
    .map((r) =>
      isTurn(r)
        ? { urls: splitUrls(r.urls), username: r.username.trim(), credential: r.credential }
        : { urls: splitUrls(r.urls), username: null, credential: null },
    );
