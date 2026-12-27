<script lang="ts">
  import { WIRINGS, type Wiring } from '@/lib/audio/wiring';
  import { t } from '@/lib/i18n';
  import Choice from '@/pages/settings/Choice.svelte';
  /** "How the microphones are wired", shared by first-time setup and audio settings. */
  let { value, onchange }: { value: Wiring | null; onchange: (w: Wiring) => void } = $props();
</script>

<Choice
  label={t('wiring.title')}
  {value}
  options={WIRINGS.map((w) => ({ value: w, label: t(`wiring.${w}.l`), hint: t(`wiring.${w}.h`) }))}
  {onchange}
>
  {#snippet extra(w)}{#if w !== 'playback'}<small class="n">
        {t(`wiring.${w}.n`)}
      </small>{/if}{/snippet}
</Choice>

<style>
  .n {
    color: var(--ink) !important;
    font-size: var(--t-xs);
  }
</style>
