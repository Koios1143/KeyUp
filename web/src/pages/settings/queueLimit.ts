import type { Profile } from '@/lib/api';
import { t } from '@/lib/i18n';

const songs = (n: number) => t('settings.party.songs', { n });
/**
 * An account's own queue limit: without a value it follows `party.max_per_person`; 0 is unlimited.
 */
export const limitValue = (p: Pick<Profile, 'queue_limit'>) =>
  p.queue_limit == null ? 'rule' : String(p.queue_limit);
export const limitFrom = (v: string) => (v === 'rule' ? null : Number(v));
/** Menu options. `rule` is the current limit in the general settings, null for unlimited. */
export function limitOptions(rule: number | null | undefined, now: string) {
  const n = Array.from({ length: 20 }, (_, i) => i + 1),
    own = Number(now);
  if (own > 20) n.push(own);
  return [
    {
      value: 'rule',
      label: t('settings.users.limit_rule', {
        n: rule ? songs(rule) : t('settings.party.unlimited'),
      }),
    },
    { value: '0', label: t('settings.party.unlimited') },
    ...n.map((x) => ({ value: String(x), label: songs(x) })),
  ];
}
