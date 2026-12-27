<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type PlanItem } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { tally } from '@/lib/progress';
  import { session } from '@/lib/state/session.svelte';
  import Button from './Button.svelte';
  import { bytes } from './format';

  /**
   * Download progress of models and tools. Readable only by the owner; shows nothing when nothing
   * is downloading.
   * `ids` are the items just started; without them, follow whatever is downloading now. `onleave`
   * is for wrapping up before opening settings.
   */
  let { ids = [], onleave }: { ids?: string[]; onleave?: (to: string) => void } = $props();
  const TO = '/settings/models?f=models';
  let items = $state.raw<PlanItem[]>([]),
    seen = $state.raw(new Set<string>());
  const now = $derived(tally(items, seen));
  onMount(() => {
    if (!session.isOwner) return;
    let live = true,
      timer: ReturnType<typeof setTimeout> | undefined;
    seen = new Set(ids);
    const read = async () => {
      try {
        const p = await api.modelPlan();
        if (!live) return;
        items = p.items;
        const more = p.items.filter((i) => i.state === 'downloading' && !seen.has(i.id));
        if (more.length) seen = new Set([...seen, ...more.map((i) => i.id)]);
      } catch {
        /* Read on the next round */
      }
      if (live)
        timer = setTimeout(read, items.some((i) => i.state === 'downloading') ? 1500 : 10_000);
    };
    void read();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  });
</script>

{#if now.total}
  <div class="g">
    <p>
      {now.busy
        ? t('common.getting', { size: bytes(now.total) })
        : now.failed
          ? t('common.getting_failed', { n: now.failed })
          : t('common.getting_done')}
    </p>
    {#if now.busy}<div class="bar">
        <i
          role="progressbar"
          aria-label={t('common.getting_label')}
          aria-valuenow={Math.floor(now.part * 100)}
          aria-valuemin={0}
          aria-valuemax={100}
        >
          <u style:transform="scaleX({now.part})"></u>
        </i><span class="num">{Math.floor(now.part * 100)}%</span>
      </div>{/if}
    {#if now.held}<p class="wait">{t('common.scanning')}</p>{/if}
    {#if now.busy || now.failed}{#if onleave}<Button variant="ghost" onclick={() => onleave(TO)}>
          {t('common.getting_open')}
        </Button>{:else}<Button variant="ghost" href={TO}>
          {t('common.getting_open')}
        </Button>{/if}{/if}
  </div>
{/if}

<style>
  .g {
    display: grid;
    gap: 8px;
    width: min(100%, 460px);
    text-align: left;
    justify-items: start;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 14px;
    width: 100%;
  }
  i {
    flex: 1;
    height: 4px;
    border-radius: 2px;
    background: var(--fill-3);
    overflow: hidden;
  }
  u {
    display: block;
    height: 100%;
    background: var(--accent);
    transform-origin: 0;
    transition: transform 0.4s linear;
  }
  span {
    font-size: var(--t-sm);
  }
  .wait {
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  .g > :global(.b) {
    margin-left: calc(-20px * var(--scale));
  }
</style>
