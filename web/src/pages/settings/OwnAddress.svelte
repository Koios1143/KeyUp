<script lang="ts">
  import { link, type AddressCheck } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import { errorText, store } from './store.svelte';

  /**
   * Check that the custom URL reaches this computer. Once the URL is changed, the earlier result no
   * longer counts.
   */
  const url = $derived(store.s!.network.public_url);
  let r = $state.raw<AddressCheck | null>(null),
    error = $state<string | null>(null),
    busy = $state(false);
  const now = $derived(r && r.url === url ? r : null);
  async function check() {
    busy = true;
    error = null;
    r = null;
    try {
      await store.settled();
      r = await link.check();
    } catch (e) {
      error = errorText(e);
    }
    busy = false;
  }
</script>

{#if url}
  <div class="own">
    <Button onclick={check} {busy}>{busy ? t('link.own.checking') : t('link.own.check')}</Button>
    <div aria-live="polite">
      {#if error}<p class="warn">{error}</p>{:else if now?.problem}<p class="warn">
          {t(`link.problem.${now.problem}`)}
        </p>
        <p class="dim">{t('link.own.self')}</p>{:else if now}<p>
          {t('link.own.ok', { ms: Math.round(now.latency_ms) })}
        </p>{/if}{#if url.startsWith('http:')}<p class="warn">{t('link.own.http')}</p>{/if}
    </div>
  </div>
{/if}

<style>
  .own {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: 10px 18px;
    padding-bottom: 14px;
  }
  .own > div {
    flex: 1 1 280px;
    max-width: 60ch;
    padding-top: 9px;
  }
  p {
    font-size: var(--t-sm);
    text-wrap: pretty;
  }
  .warn {
    color: var(--warn);
  }
</style>
