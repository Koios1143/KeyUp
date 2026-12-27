<script lang="ts">
  import type { Difficulty } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import Choice from './Choice.svelte';
  import Row from './Row.svelte';
  import { label } from './sections';
  import { store } from './store.svelte';
  import Switch from './Switch.svelte';
  const s = $derived(store.s!);
</script>

<Switch
  id="f_scoring"
  checked={s.features.scoring}
  onchange={(v) => store.save({ features: { scoring: v } })}
/>
{#if s.features.scoring}<Row id="difficulty" stack>
    <Choice
      label={label('difficulty')}
      value={s.difficulty}
      options={(['easy', 'normal', 'hard'] as Difficulty[]).map((v) => ({
        value: v,
        label: t(`settings.scoring.${v}.l`),
        hint: t(`settings.scoring.${v}.h`),
      }))}
      onchange={(v) => store.save({ difficulty: v })}
    />
  </Row>{/if}
