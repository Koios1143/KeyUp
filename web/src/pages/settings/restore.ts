import type { BackupEffect, BackupMode, ErrorCode } from '@/lib/api';
import { t } from '@/lib/i18n';

const some = (names: string[]) =>
  names.length > 5
    ? t('settings.backup.more', {
        names: names.slice(0, 5).join(t('common.sep.and')),
        n: names.length,
      })
    : names.join(t('common.sep.and'));
/**
 * Changes the restore will make, one per line; `bad` marks those that lose data or need attention.
 * An empty array when nothing changes.
 */
export function lines(e: BackupEffect): { text: string; bad: boolean }[] {
  const out: { text: string; bad: boolean }[] = [],
    add = (yes: unknown, text: string, bad = false) => {
      if (yes) out.push({ text, bad });
    };
  add(
    e.accounts_removed.length,
    t('settings.backup.accounts_removed', { names: some(e.accounts_removed) }),
    true,
  );
  add(
    e.performances_removed || e.playlists_removed || e.favorites_removed,
    t('settings.backup.removed', {
      list: counts(e.performances_removed, e.favorites_removed, e.playlists_removed),
    }),
    true,
  );
  add(e.needs_pin.length, t('settings.backup.needs_pin', { names: some(e.needs_pin) }), true);
  add(e.demoted.length, t('settings.backup.demoted', { names: some(e.demoted) }), true);
  add(
    e.accounts_added.length,
    t('settings.backup.accounts_added', { names: some(e.accounts_added) }),
  );
  add(
    e.accounts_updated.length,
    t('settings.backup.accounts_updated', { names: some(e.accounts_updated) }),
  );
  add(
    e.renamed.length,
    t('settings.backup.renamed', { list: some(e.renamed.map((r) => `${r.from} → ${r.to}`)) }),
  );
  add(
    e.performances_added || e.playlists_added || e.favorites_added,
    t('settings.backup.added', {
      list: counts(e.performances_added, e.favorites_added, e.playlists_added),
    }),
  );
  add(e.missing_songs, t('settings.backup.missing', { n: e.missing_songs }));
  return out;
}
export const counts = (performances: number, favorites: number, playlists: number) =>
  [
    performances && t('settings.backup.n_performances', { n: performances }),
    favorites && t('settings.backup.n_favorites', { n: favorites }),
    playlists && t('settings.backup.n_playlists', { n: playlists }),
  ]
    .filter(Boolean)
    .join(t('common.sep.and'));
/**
 * Replacing with the backup's content touches existing data, so it is the default only when this
 * computer has no other accounts or scores yet.
 */
export const suggest = (e: BackupEffect): BackupMode =>
  e.accounts_removed.length || e.performances_removed || e.playlists_removed || e.favorites_removed
    ? 'merge'
    : 'replace';

export const READ_ERRORS = (): Partial<Record<ErrorCode, string>> => ({
  invalid_input: t('settings.backup.bad_file'),
  unsupported_format: t('settings.backup.newer'),
  not_found: t('settings.backup.gone'),
});
export const RESTORE_ERRORS = (): Partial<Record<ErrorCode, string>> => ({
  invalid_input: t('settings.backup.pin_need'),
  forbidden: t('settings.backup.pin_wrong'),
  rate_limited: t('profile.login.locked'),
  not_found: t('settings.backup.expired'),
  conflict: t('settings.backup.busy'),
});
