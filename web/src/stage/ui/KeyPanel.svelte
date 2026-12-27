<script lang="ts">
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { keyText } from '@/lib/ui/format';
  import Slider from '@/lib/ui/Slider.svelte';
  /**
   * `rated`: whether speed can be changed. When singing together the speed is shared, and only the
   * room host can change it.
   */
  let { can, rated = can }: { can: boolean; rated?: boolean } = $props();
  const tr = $derived(room.transport),
    RATES = [0.75, 0.9, 1, 1.1, 1.25];
  let wait: ReturnType<typeof setTimeout> | undefined;
  const key = (key: number) => room.send({ type: 'set_key', key }),
    rate = (rate: number) => room.send({ type: 'set_rate', rate }),
    later = (f: () => void) => {
      clearTimeout(wait);
      wait = setTimeout(f, 120);
    };
</script>

{#if tr}
  {#if !can && !rated}<p class="dim">{t('stage.dock.not_yours')}</p>{/if}
  <Slider
    label={t('common.key')}
    min={-12}
    max={12}
    step={1}
    value={tr.key}
    disabled={!can}
    format={keyText}
    oninput={(v) => later(() => key(v))}
  />
  <div class="row">
    <Button disabled={!can || tr.key === 0} onclick={() => key(0)}>
      {t('stage.dock.original')}
    </Button>
  </div>
  {#each [['male', [-4, -5]], ['female', [4, 5]]] as const as [name, keys] (name)}<div
      class="pick"
      role="group"
      aria-label={t(`stage.dock.${name}`)}
    >
      <b>{t(`stage.dock.${name}`)}</b>{#each keys as k (k)}<button
          type="button"
          class="num"
          disabled={!can}
          aria-pressed={tr.key === k}
          onclick={() => key(k)}
        >
          {keyText(k)}
        </button>{/each}
    </div>{/each}
  <div class="rate">
    <Slider
      label={t('common.rate')}
      min={50}
      max={150}
      step={5}
      value={Math.round(tr.rate * 100)}
      disabled={!rated}
      format={(v) => `${v}%`}
      oninput={(v) => later(() => rate(v / 100))}
    />
  </div>
  <div class="pick" role="group" aria-label={t('common.rate')}>
    {#each RATES as r (r)}<button
        type="button"
        class="num"
        disabled={!rated}
        aria-pressed={Math.abs(tr.rate - r) < 0.001}
        onclick={() => rate(r)}
      >
        {Math.round(r * 100)}%
      </button>{/each}
  </div>
{/if}

<style>
  .row {
    padding: 4px 0 10px;
  }
  .pick {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: calc(var(--ctl) + 8px);
  }
  b {
    flex: 1;
    font-size: var(--t-sm);
    font-weight: 700;
  }
  .rate {
    margin-top: 14px;
  }
  .pick button {
    min-width: calc(60px * var(--scale));
    min-height: var(--ctl);
    border-radius: 99px;
    font-weight: 700;
    color: var(--ink-2);
    flex: 0 1 auto;
    padding: 0 10px;
  }
  .rate + .pick button {
    flex: 1;
    min-width: 0;
    padding: 0 4px;
  }
  .pick button:hover {
    background: var(--fill);
    color: var(--ink);
  }
  .pick [aria-pressed='true'] {
    background: var(--fill-3);
    color: var(--ink);
  }
  .num:disabled {
    opacity: 0.4;
  }
</style>
