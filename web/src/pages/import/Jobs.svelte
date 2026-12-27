<script lang="ts">
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Confirm from '../settings/Confirm.svelte';
  import Job from './Job.svelte';
  import { eta } from './parse';
  import { groups, latest, overall, type Group } from './progress';
  import { reviews } from './reviews.svelte';
  import { imports as im } from './store.svelte';
  /**
   * Import progress: overall progress, then grouped into needs a decision, running, waiting, failed
   * and done.
   */
  /**
   * Songs that are processed and only waiting for this person to check are listed under "Needs your
   * confirmation". Ones still processing stay here so their positions do not change.
   */
  const asked = $derived(new Set(reviews.mine.map((j) => j.id)));
  const g = $derived(
      groups(
        latest(im.jobs).filter((j) => j.state !== 'done' || !(j.review || asked.has(j.id))),
        session.isOwner,
      ),
    ),
    all = $derived(overall(im.jobs)),
    LIMIT: Record<Group, number> = { ask: 5, running: 20, waiting: 3, failed: 5, done: 3 };
  let open = $state<Partial<Record<Group, boolean>>>({}),
    ask = $state(false);
  const left = $derived.by(() => {
    if (!all?.eta) return '';
    const e = eta(all.eta);
    return t('import.eta', { t: t(`import.eta_${e.unit}`, { n: e.n }) });
  });
</script>

<section>
  <header>
    <h2>{t('import.progress')}</h2>
    {#if all && all.total > 1}<span class="num">
        {t('import.overall', { done: all.done, total: all.total })}
      </span>{/if}
  </header>
  {#if all}
    {#if all.total > 1}<i
        class="bar"
        role="progressbar"
        aria-label={t('import.progress')}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(all.progress * 100)}
      >
        <u style:transform="scaleX({all.progress})"></u>
      </i>{#if left}<p class="num">{left}</p>{/if}{/if}
    <p class="dim">{t('import.background')}</p>
  {/if}
  {#if im.failed}<p class="warn">{t('import.failed_list')}</p>{/if}
  {#each Object.entries(g) as [k, list] (k)}
    {const id = $derived(k as Group)}
    {#if list.length}
      <div class="g">
        <h3>{t(`import.group.${id}`)}<span class="num">{list.length}</span></h3>
        {#if id === 'failed'}<Button
            variant="ghost"
            busy={im.tidying}
            onclick={() => im.retryAll(list)}
          >
            {t('import.retry_all')}
          </Button>{:else if id === 'done'}<Button
            variant="ghost"
            busy={im.tidying}
            onclick={() => im.clearDone(list)}
          >
            {t('import.clear_done')}
          </Button>{:else if id === 'waiting' && list.length > 1}<Button
            variant="ghost"
            busy={im.tidying}
            onclick={() => (ask = true)}
          >
            {t('import.cancel_waiting')}
          </Button>{/if}
      </div>
      <ul>
        {#each open[id] ? list : list.slice(0, LIMIT[id]) as j (j.id)}<Job job={j} />{/each}
      </ul>
      {#if list.length > LIMIT[id]}<Button
          variant="ghost"
          aria-expanded={!!open[id]}
          onclick={() => (open[id] = !open[id])}
        >
          {open[id] ? t('import.fewer') : t('import.older', { n: list.length })}
        </Button>{/if}
    {/if}
  {/each}
  {#if !im.jobs.length && im.loaded && !im.failed}<p class="dim">{t('import.idle')}</p>{/if}
</section>
<Confirm
  bind:open={ask}
  title={t('import.cancel_waiting_q', { n: g.waiting.length })}
  hint={t('import.cancel_waiting_h')}
  action={t('import.cancel_waiting')}
  onyes={() => im.cancelAll(g.waiting)}
/>

<style>
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: var(--ctl);
    gap: 16px;
  }
  header span {
    font-weight: 700;
  }
  p {
    font-size: var(--t-sm);
  }
  p.num {
    font-weight: 700;
  }
  .warn {
    color: var(--warn);
    margin-top: 10px;
  }
  .bar {
    display: block;
    height: 6px;
    margin: 4px 0 10px;
    border-radius: 3px;
    background: var(--fill-2);
    overflow: hidden;
  }
  .bar u {
    display: block;
    height: 100%;
    background: var(--accent);
    transform-origin: 0;
    transition: transform 0.6s linear;
  }
  .g {
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: var(--ctl);
    margin-top: 20px;
    border-bottom: 1px solid var(--line);
  }
  h3 {
    font-size: var(--t-md, 1rem);
    font-weight: 700;
  }
  h3 span {
    margin-left: 10px;
    color: var(--ink-2);
    font-weight: 500;
  }
</style>
