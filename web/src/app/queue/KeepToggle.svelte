<script lang="ts">
  import { Check } from '@lucide/svelte';
  import type { QueueItem } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { ordered } from './ordered.svelte';
  /** "Keep in library after singing". Can be changed any time before it has been sung. */
  let { q }: { q: QueueItem } = $props();
</script>

<button
  type="button"
  role="switch"
  aria-checked={q.keep}
  onclick={() => ordered.setKeep(q, !q.keep)}
>
  <span class={['ck', { on: q.keep }]}>
    {#if q.keep}<Check size={16} strokeWidth={3} />{/if}
  </span><span><b>{t('order.keep')}</b><small>{t('order.keep_h')}</small></span>
</button>

<style>
  button {
    display: flex;
    align-items: center;
    gap: 14px;
    width: 100%;
    min-height: 56px;
    text-align: left;
  }
  b,
  small {
    display: block;
    line-height: 1.45;
  }
  b {
    font-weight: 700;
  }
  small {
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  .ck {
    flex: none;
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    border-radius: 8px;
    border: 2px solid var(--ink-3);
  }
  .ck.on {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--on-accent);
  }
</style>
