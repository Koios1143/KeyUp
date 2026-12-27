<script lang="ts">
  import { t } from '@/lib/i18n';
  import Choice from './Choice.svelte';
  /**
   * Queue order. Shared by the party rules and the queue menu; `fair` is the `party.fair_queue`
   * setting.
   */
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
