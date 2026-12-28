<script lang="ts">
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import { devices } from './devices.svelte';
</script>

{#if devices.access === 'insecure' && !devices.native}<p class="warn">
    {t('settings.audio.insecure')}
  </p>
{:else if devices.access === 'denied'}<p class="warn">{t('settings.audio.denied')}</p>
{:else if devices.access === 'unknown' && !devices.loading && (!devices.native || devices.onHost)}<div>
    <p class="dim">{t('settings.audio.allow_hint')}</p>
    <Button onclick={() => devices.allow()}>{t('settings.audio.allow')}</Button>
  </div>
{:else if !devices.loading && !devices.inputs.length && !devices.failed}<p class="warn">
    {t('settings.audio.none')}
  </p>{/if}

<style>
  p {
    max-width: 60ch;
    font-size: var(--t-sm);
  }
  .warn {
    color: var(--warn);
    padding: 6px 0;
  }
  div {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px 20px;
    padding: 6px 0;
  }
  div p {
    flex: 1 1 260px;
  }
</style>
