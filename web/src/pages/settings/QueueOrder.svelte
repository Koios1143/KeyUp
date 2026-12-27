<script lang="ts">
  import { t } from '@/lib/i18n';
  import Choice from './Choice.svelte';
  /** 點歌順序。派對規則與待唱清單的選單共用；`fair` 為設定的 `party.fair_queue`。 */
  let { fair, onchange }: { fair: boolean; onchange: (fair: boolean) => void } = $props();
</script>

<Choice
  label={t('settings.items.fair_queue.l')}
  value={fair ? 'turns' : 'asked'}
  options={(['asked', 'turns'] as const).map((v) => ({
    value: v,
    label: t(`settings.party.${v}.l`),
    hint: t(`settings.party.${v}.h`),
  }))}
  onchange={(v) => onchange(v === 'turns')}
/>
