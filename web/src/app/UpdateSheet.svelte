<script lang="ts">
  import { t } from '@/lib/i18n';
  import { desktop, updates } from '@/lib/state/updates.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  /**
   * Ask the owner whether to update when a new version is available. updates.watch decides when it
   * appears.
   */
  const u = $derived(updates.now),
    working = $derived(u?.state === 'downloading' || u?.state === 'installing');
  const part = $derived(
    u?.state === 'downloading' ? (u.total ? Math.min(1, u.done / u.total) : 0) : 1,
  );
  const problem = $derived(
    updates.running
      ? null
      : (updates.refused ?? (u?.state === 'failed' ? (u.offline ? 'offline' : 'failed') : null)),
  );
  const page = () => void desktop!.update!.page();
  /** Clicks right after it appears do not count. */
  const act = (f: () => void) => () => {
    if (updates.settled) f();
  };
</script>

<Sheet
  bind:open={
    () => updates.open,
    (on) => {
      if (!on) updates.later();
    }
  }
  title={t('settings.update.title', { v: updates.version })}
  center
>
  <div class="up">
    {#if working}
      <p class="num" role="status">
        {u?.state === 'downloading'
          ? t('settings.update.downloading', { n: Math.round(part * 100) })
          : t('settings.update.installing')}
      </p>
      <i
        class="bar"
        role="progressbar"
        aria-label={t('settings.update.title', { v: updates.version })}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(part * 100)}
      >
        <u style:transform="scaleX({part})"></u>
      </i>
    {:else}
      <p>{t(u?.can_install ? 'settings.update.text' : 'settings.update.manual')}</p>
      {#if problem}<p class="bad" role="alert">{t(`settings.update.${problem}`)}</p>{/if}
      {#if u?.can_install}<button type="button" class="notes" onclick={act(page)}>
          {t('settings.update.notes')}
        </button>{/if}
      <div class="foot">
        <span>
          <Button variant="ghost" disabled={updates.running} onclick={act(() => updates.skip())}>
            {t('settings.update.skip')}
          </Button>
        </span>
        <div>
          <Button disabled={updates.running} onclick={act(() => updates.later())}>
            {t('settings.update.later')}
          </Button>
          {#if u?.can_install}<Button
              variant="primary"
              busy={updates.running}
              onclick={act(() => void updates.install())}
            >
              {t(problem ? 'common.retry' : 'settings.update.now')}
            </Button>
          {:else}<Button
              variant="primary"
              onclick={act(() => {
                page();
                updates.later();
              })}
            >
              {t('settings.update.page')}
            </Button>{/if}
        </div>
      </div>
    {/if}
  </div>
</Sheet>

<style>
  .up {
    display: grid;
    gap: 14px;
  }
  p {
    margin: 0;
    color: var(--ink-2);
  }
  .bad {
    color: #ffb4a8;
  }
  .notes {
    justify-self: start;
    min-height: 44px;
    font-weight: 700;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .bar {
    display: block;
    height: 4px;
    margin: 2px 0 8px;
    border-radius: 2px;
    background: var(--fill-2);
    overflow: hidden;
  }
  .bar u {
    display: block;
    height: 100%;
    background: var(--accent);
    transform-origin: 0;
    transition: transform 0.5s linear;
  }
  .foot,
  .foot div {
    display: flex;
    flex-wrap: wrap-reverse;
    gap: 10px;
    justify-content: flex-end;
  }
  .foot span {
    display: grid;
    margin-right: auto;
  }
  @media (max-width: 759px) {
    .foot,
    .foot div {
      flex-flow: column-reverse;
    }
    .foot span {
      margin: 0;
    }
  }
</style>
