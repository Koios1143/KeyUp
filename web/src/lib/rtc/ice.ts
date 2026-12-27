import type { IceServer } from '../api/types';

/** 使用者自訂的 ICE 伺服器，存在這台裝置。主機有設定時以主機為準（`managedIce`）。 */
export type IceSetting = { stun: string; turn: string; username: string; credential: string };
export const DEFAULT_STUN = 'stun:stun.cloudflare.com:3478';
export const DEFAULT_ICE: IceSetting = {
  stun: DEFAULT_STUN,
  turn: '',
  username: '',
  credential: '',
};
const KEY = 'kara_ice',
  OK = /^(stun|stuns|turn|turns):[^\s?]+(\?transport=(udp|tcp))?$/i;
export const splitUrls = (s: string) => s.split(/[\s,]+/).filter(Boolean);
export const validUrls = (s: string, kind: 'stun' | 'turn') =>
  splitUrls(s).every((u) => OK.test(u) && u.toLowerCase().startsWith(kind));
export function loadIce(): IceSetting {
  try {
    const s = JSON.parse(localStorage.getItem(KEY) ?? 'null');
    if (s && typeof s === 'object') return { ...DEFAULT_ICE, ...s };
  } catch {
    /* 用預設 */
  }
  return { ...DEFAULT_ICE };
}
export function saveIce(s: IceSetting) {
  try {
    localStorage.setItem(KEY, JSON.stringify(s));
  } catch {
    /* 私密瀏覽 */
  }
}
export function toServers(s: IceSetting): RTCIceServer[] {
  const stun = splitUrls(s.stun).filter((u) => validUrls(u, 'stun')),
    turn = splitUrls(s.turn).filter((u) => validUrls(u, 'turn')),
    out: RTCIceServer[] = [];
  if (stun.length) out.push({ urls: stun });
  if (turn.length) out.push({ urls: turn, username: s.username, credential: s.credential });
  return out;
}
/** 瀏覽器遇到沒有帳號密碼的 TURN 會直接丟出錯誤，所以略過。 */
const adapt = (list: IceServer[] | null | undefined): RTCIceServer[] =>
  (list ?? [])
    .filter((s) => s.urls.length && (s.credential || s.urls.every((u) => !/^turns?:/i.test(u))))
    .map((s) => ({
      urls: s.urls,
      ...(s.username ? { username: s.username } : {}),
      ...(s.credential ? { credential: s.credential } : {}),
    }));
/** 主機統一設定的伺服器：先用加入房間時給的（登入的人含 TURN 帳號密碼），再用公開資訊裡的。 */
export function managedIce(
  welcome?: IceServer[] | null,
  info?: { ice_servers?: IceServer[] } | null,
): RTCIceServer[] {
  const w = adapt(welcome);
  return w.length ? w : adapt(info?.ice_servers);
}
/** 區網內的手機麥克風不需要任何外部伺服器。主機沒有設定時才用這台裝置的設定。 */
export function iceServers(
  online: boolean,
  welcome?: IceServer[] | null,
  info?: { ice_servers?: IceServer[] } | null,
): RTCIceServer[] {
  if (!online) return [];
  const given = managedIce(welcome, info);
  return given.length ? given : toServers(loadIce());
}
