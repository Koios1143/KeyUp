import { isPrivate } from '../settings/hostUrl';

type Info = { secure_urls: string[] } | null | undefined;
const host = (u: string) => {
  try {
    return new URL(u).hostname;
  } catch {
    return '';
  }
};
/** 手機麥克風要用的網址：HTTPS，而且在主機的區域網路。`public_url` 會排在清單最前面，但從外部網址連不上麥克風。 */
export const lanUrl = (info: Info) =>
  info?.secure_urls.find(
    (u) => u.startsWith('https:') && host(u) !== 'localhost' && isPrivate(host(u)),
  ) ?? null;
/** 目前的頁面是不是從外部網址（通道、反向代理）開啟。 */
export const outside = (hostname: string) => !isPrivate(hostname);
