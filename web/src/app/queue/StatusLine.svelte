<!-- A queued song's current state: ready, preparing, or lyrics need choosing again. -->
<script lang="ts">
  import type { ImportJob, QueueItem } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { jobText } from './format';
  import { statusOf } from './spots';
  let { q, job }: { q: QueueItem; job: ImportJob | undefined } = $props();
  const s = $derived(statusOf(q, job));
  const parts = $derived.by(() => {
    if (s.kind === 'failed')
      return [t('order.status.failed'), t(`error.${job?.error?.code ?? 'internal'}`)];
    if (s.wait) return [t('order.status.preparing'), jobText(s.wait)];
    if (s.kind === 'preparing')
      return [t('order.status.preparing'), s.mins ? t('order.status.mins', { n: s.mins }) : ''];
    if (s.kind === 'unsure') return [t('order.status.unsure')];
    return [t('order.status.ready'), s.kind === 'ready' ? '' : t(`order.status.${s.kind}`)];
  });
</script>

<small class={['num', s.tone]}>
  {#each parts.filter(Boolean) as p (p)}<span>{p}</span>{/each}{#if s.progress !== undefined}<i
      style:--p={s.progress}
    ></i>{/if}
</small>

<style>
  small {
    position: relative;
    display: flex;
    flex-wrap: wrap;
    column-gap: 12px;
    font-size: var(--t-xs);
    line-height: 1.5;
  }
  .dim {
    color: var(--ink-2);
  }
  .ok {
    color: var(--good);
  }
  .ask {
    color: var(--warn);
  }
  .bad {
    color: var(--bad);
  }
  small:has(i) {
    padding-bottom: 6px;
  }
  i {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    max-width: 240px;
    height: 2px;
    border-radius: 1px;
    background: linear-gradient(90deg, var(--ink) calc(var(--p) * 100%), var(--fill-2) 0);
    transition: --p 0.3s;
  }
</style>
