<script lang="ts">
  import { api } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import type { TakeSession } from '@/lib/take/session.svelte';
  import { MAX_DELAY } from '@/lib/take/settings';
  import Button from '@/lib/ui/Button.svelte';
  /**
   * Automatically aligns one person's vocals. Applied directly only when confident, otherwise just
   * suggested.
   */
  let {
    session: s,
    id,
    ms,
  }: { session: TakeSession; id: string; ms: (v: number) => string } = $props();
  let busy = $state(false),
    said = $state<'done' | 'none' | 'failed' | null>(null),
    maybe = $state<number | null>(null),
    ctl: AbortController | undefined;
  $effect(() => () => ctl?.abort());
  const put = (delay: number) => {
    maybe = null;
    said = 'done';
    s.setVoice(id, { delay: Math.max(-MAX_DELAY, Math.min(MAX_DELAY, Math.round(delay))) });
  };
  async function run() {
    if (busy) return;
    busy = true;
    said = null;
    maybe = null;
    const c = (ctl = new AbortController());
    try {
      const r = await api.takeDelay(id, c.signal);
      if (c.signal.aborted) return;
      if (r.delay_ms == null) said = 'none';
      else if (r.sure) put(r.delay_ms);
      else maybe = Math.round(r.delay_ms);
    } catch {
      if (!c.signal.aborted) said = 'failed';
    } finally {
      busy = false;
    }
  }
</script>

<div class="align">
  <Button onclick={run} {busy}>{t(busy ? 'take.aligning' : 'take.align')}</Button>
  <span role="status">
    {#if maybe !== null}{t('take.align_maybe', { ms: ms(maybe) })}{:else if said}{t(
        `take.align_${said}`,
      )}{/if}
  </span>{#if maybe !== null}<Button variant="ghost" onclick={() => put(maybe!)}>
      {t('take.align_use')}
    </Button>{/if}
</div>

<style>
  .align {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 12px;
    margin-top: 10px;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
</style>
