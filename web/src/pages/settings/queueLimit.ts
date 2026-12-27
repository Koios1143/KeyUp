import type { Profile } from '@/lib/api';
import { t } from '@/lib/i18n';

const songs = (n: number) => t('settings.party.songs', { n });
/** 帳號自己的待唱上限：沒有值時跟隨 `party.max_per_person`，0 為不限。 */
export const limitValue = (p: Pick<Profile, 'queue_limit'>) =>
  p.queue_limit == null ? 'rule' : String(p.queue_limit);
export const limitFrom = (v: string) => (v === 'rule' ? null : Number(v));
/** 選單內容。`rule` 是一般設定目前的上限，null 為不限。 */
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
