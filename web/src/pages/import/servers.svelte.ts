import { api, type MusicServer, type MusicServerKind, type SearchHit } from '@/lib/api';
import { t } from '@/lib/i18n';
import { serverOf } from './parse';

/** Product names, the same in every language. */
export const KINDS: Record<MusicServerKind, string> = {
  jellyfin: 'Jellyfin',
  subsonic: 'Navidrome / Subsonic',
  plex: 'Plex',
};
/** Where songs are searched: a website, or the id of a connected music server. */
export type Site = string;
const FRESH = 60_000;

/** The connected music servers, which are searched together with the websites. */
class Servers {
  list = $state.raw<MusicServer[]>([]);
  private at = -FRESH;
  /** Never fails: without the list, only the websites are searched. */
  async ready(): Promise<Site[]> {
    if (performance.now() - this.at >= FRESH)
      try {
        this.set(await api.musicServers());
      } catch {
        /* Asked again with the next search */
      }
    return this.list.map((s) => s.id);
  }
  /** After reading or changing them in the settings. */
  set(list: MusicServer[]) {
    this.list = list;
    this.at = performance.now();
  }
}
export const servers = new Servers();

export const siteOf = (h: Pick<SearchHit, 'platform' | 'url'>): Site =>
  serverOf(h.url) ?? h.platform;
export function siteName(site: Site): string {
  if (site === 'youtube' || site === 'bilibili' || site === 'local') return t(`import.${site}`);
  return servers.list.find((s) => s.id === site)?.name ?? t('import.other');
}
/** "Album" and how many songs are on it. Empty for a single song. */
export const listFacts = (h: Pick<SearchHit, 'list'>): string[] =>
  !h.list
    ? []
    : [
        t(`import.list.${h.list.kind}`),
        ...(h.list.count ? [t('common.songs_count', { n: h.list.count })] : []),
      ];
/** The page of a search result. Songs on a music server have none. */
export const pageOf = (h: Pick<SearchHit, 'url'>) => (/^https?:/.test(h.url) ? h.url : undefined);
