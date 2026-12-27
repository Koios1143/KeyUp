<script lang="ts">
  import type { ImportJob, ModelAnswer, ModelRequest, PlanItem } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { expand } from '../settings/downloads';
  import Downloads from '../settings/Downloads.svelte';
  import { codeText, imports } from './store.svelte';
  /** Choices when a model is missing. List what this song needs before downloading. */
  let { job, q }: { job: ImportJob; q: ModelRequest } = $props();
  let busy = $state(false),
    sheet = $state(false),
    items = $state.raw<PlanItem[]>([]),
    free = $state(0);
  const away = $derived(!!job.host),
    names = $derived(q.items.map((i) => i.name).join(t('common.sep.and')));
  async function say(a: ModelAnswer) {
    if (busy) return;
    busy = true;
    await imports.answerModels(job, a);
    busy = false;
  }
  async function show() {
    if (busy) return;
    busy = true;
    try {
      ({ items, free } = await expand(q.items, q.lang));
      sheet = true;
    } catch (e) {
      toast(codeText(e), 'bad');
    }
    busy = false;
  }
</script>

<div>
  <small>{names}</small>
  {#if q.lang}<small>{t('import.need.lang', { lang: t(`common.lang.${q.lang}`) })}</small>{/if}
  {#if q.error}<small class="bad">
      {t('import.need.failed', { e: t(`error.${q.error.code}`) })}
    </small>{/if}
  {#if away}<small>
      {t('import.need.host', { name: job.host ?? '' })}
    </small>{:else if !session.isOwner}<small>{t('import.need.owner')}</small>{/if}
  <p>
    {#if !away && session.isOwner}<Button variant="primary" disabled={busy} onclick={show}>
        {t('import.need.get')}
      </Button>{/if}{#if q.can_use_installed}<Button
        disabled={busy}
        onclick={() => say('use_installed')}
      >
        {t('import.need.installed')}
      </Button>{/if}{#if q.can_skip}<Button
        variant="ghost"
        disabled={busy}
        onclick={() => say('lyrics_only')}
      >
        {t('import.need.skip')}
      </Button>{/if}
  </p>
</div>
<Downloads bind:open={sheet} {items} {free} onyes={() => say('download')} />

<style>
  div {
    display: grid;
    gap: 2px;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
    overflow-wrap: anywhere;
  }
  .bad {
    color: var(--bad);
  }
  p {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 8px;
  }
</style>
