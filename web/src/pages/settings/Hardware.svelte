<script lang="ts">
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import { models } from './modelStore.svelte';
  const hw = $derived(models.hw),
    gb = (mb: number) => (mb / 1024).toFixed(mb < 10240 ? 1 : 0);
</script>

{#if hw}
  <dl>
    <dt>{t('settings.models.gpu')}</dt>
    <dd>
      {#each hw.gpus as g (g.name)}<span>
          {g.name}<small class="num">
            {t('settings.models.vram', { total: gb(g.vram_total_mb), free: gb(g.vram_free_mb) })}
          </small>
        </span>{:else}{t('settings.models.no_gpu')}{/each}
    </dd>
    <dt>{t('settings.models.cpu')}</dt>
    <dd>
      {hw.cpu}<small class="num">
        {t('settings.models.cores', { n: hw.cores, t: hw.threads || hw.cores })}
      </small>
    </dd>
    <dt>{t('settings.models.ram')}</dt>
    <dd class="num">{gb(hw.ram_mb)} GB</dd>
    <dt>{t('settings.models.disk')}</dt>
    <dd class="num">{Math.round(hw.disk_free_gb * 1.073741824)} GB</dd>
  </dl>
  {#if hw.gpus.some((g) => !g.mps && g.vram_free_mb < g.vram_total_mb * 0.35)}<p class="warn">
      {t('settings.models.busy')}
    </p>{/if}
{:else if models.hwError}<p class="warn">
    {t('settings.models.hw_failed')}
    <Button onclick={() => models.hardware()}>{t('common.retry')}</Button>
  </p>
{:else}<p class="dim">{t('common.loading')}</p>{/if}

<style>
  dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 6px 24px;
  }
  dt {
    color: var(--ink-2);
  }
  dd {
    font-weight: 700;
  }
  dd span {
    display: block;
  }
  small {
    font-weight: 500;
    font-size: var(--t-xs);
    color: var(--ink-2);
    margin-left: 12px;
  }
  .warn {
    color: var(--warn);
    margin-top: 12px;
    max-width: 60ch;
  }
</style>
