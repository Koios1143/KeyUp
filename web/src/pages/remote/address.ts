import { isPrivate } from '../settings/hostUrl';

type Info = { secure_urls: string[] } | null | undefined;
const host = (u: string) => {
  try {
    return new URL(u).hostname;
  } catch {
    return '';
  }
};
/**
 * The URL for using a phone as a microphone: HTTPS and on the host's local network. `public_url` is
 * listed first, but microphones cannot connect through an external URL.
 */
export const lanUrl = (info: Info) =>
  info?.secure_urls.find(
    (u) => u.startsWith('https:') && host(u) !== 'localhost' && isPrivate(host(u)),
  ) ?? null;
/** Whether the current page was opened from an external URL (tunnel, reverse proxy). */
export const outside = (hostname: string) => !isPrivate(hostname);
