<script lang="ts">
  import { onMount } from 'svelte';
  import type { PlanItem } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { bytes } from '@/lib/ui/format';
  import { expand, sum } from '../settings/downloads';
  import Downloads from '../settings/Downloads.svelte';
  import { codeText, imports as im } from './store.svelte';
  /** Tools needed for online search that have not been downloaded. */
  onMount(() => void im.follow());
  let busy = $state(false),
    sheet = $state(false),
    items = $state.raw<PlanItem[]>([]),
    free = $state(0);
  async function show() {
    if (busy) return;
    busy = true;
    try {
      ({ items, free } = await expand(im.need));
      if (items.every((i) => i.state === 'ready')) void im.getTools(items.map((i) => i.id));
      else sheet = true;
    } catch (e) {
      toast(codeText(e), 'bad');
    }
    busy = false;
  }
</script>

<section role="status">
  {#if im.getting !== null}<b class="num">
      {t('import.tools.getting', { n: Math.round(im.getting * 100) })}
    </b>
  {:else}<b>{t('import.tools.title')}</b>{/if}
  <p>
    {t('import.tools.items', {
      names: im.need.map((i) => i.name).join(t('common.sep.and')),
      size: bytes(sum(im.need)),
    })}{session.isOwner ? '' : t('import.tools.owner')}
  </p>
  {#if im.getting !== null}<i
      role="progressbar"
      aria-label={t('import.tools.title')}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(im.getting * 100)}
    >
      <u style:transform="scaleX({im.getting})"></u>
    </i>{#if im.scanning}<p>{t('common.scanning')}</p>{/if}
  {:else if session.isOwner}<div>
      <Button variant="primary" disabled={busy} onclick={show}>{t('import.need.get')}</Button>
    </div>{/if}
</section>
<Downloads
  bind:open={sheet}
  {items}
  {free}
  note={t('import.tools.then')}
  onyes={(ids) => im.getTools(ids)}
/>

<style>
  section {
    display: grid;
    gap: 4px;
  }
  b {
    font-size: var(--t-md);
    font-weight: 700;
  }
  p {
    color: var(--ink-2);
    font-size: var(--t-sm);
    max-width: 60ch;
  }
  div {
    margin-top: 8px;
  }
  i {
    height: 4px;
    max-width: 420px;
    margin-top: 6px;
    border-radius: 2px;
    background: var(--fill-2);
    overflow: hidden;
  }
  u {
    display: block;
    height: 100%;
    background: var(--accent);
    transform-origin: 0;
    transition: transform 0.6s linear;
  }
</style>
