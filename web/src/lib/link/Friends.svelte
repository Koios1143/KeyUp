<script lang="ts">
  import { UserPlus } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import PinSheet from '@/pages/settings/PinSheet.svelte';
  import { invite } from './link.svelte';

  /**
   * Invite friends outside the network: one button, followed by progress and reasons. Shown only to
   * the owner. With `quiet`, it is not the page's main action.
   */
  let { quiet = false }: { quiet?: boolean } = $props();
  const s = $derived(invite.s),
    tool = $derived(s?.tool),
    failed = $derived(s?.state === 'failed');
  let ask = $state(false),
    pin = $state(false);
  $effect(() => invite.watch());
  async function start(download = false) {
    ask = false;
    await invite.start(download);
    if (invite.s?.state === 'needs_download') ask = true;
    if (invite.error === 'pin_too_short') pin = true;
  }
  async function stop() {
    await invite.stop();
    if (!invite.error) toast(t('link.friends.stopped'));
  }
</script>

<div class="friends" aria-live="polite">
  {#if !s}<p class="dim">{t('common.loading')}</p>
  {:else if s.state === 'downloading' || s.state === 'starting'}
    <p>
      {s.state === 'starting'
        ? t('link.friends.starting')
        : t('link.friends.downloading', { p: Math.round((tool?.progress ?? 0) * 100) })}
    </p>
    <div class={['bar', { wait: s.state === 'starting' }]} aria-hidden="true">
      <i style:width={s.state === 'starting' ? null : `${(tool?.progress ?? 0) * 100}%`}></i>
    </div>
    <div class="act"><Button onclick={stop}>{t('common.cancel')}</Button></div>
  {:else if s.url}
    {#if s.changed}<p class="warn">{t('link.friends.changed')}</p>{/if}
    {#if failed && s.problem}<p class="warn">
        <b>{t('link.friends.trouble')}</b>
        {t(`link.problem.${s.problem}`)}
      </p>{:else}<p class="dim">{t('link.friends.ready')}</p>{/if}
    <div class="act">
      <Button onclick={stop} busy={invite.busy}>{t('link.friends.stop')}</Button><Button
        variant="ghost"
        href="/help/hosting"
      >
        {t('link.friends.how')}
      </Button>
    </div>
  {:else}
    {#if failed && s.problem}<p class="warn">
        <b>{t('link.friends.failed')}</b><br />{t(`link.problem.${s.problem}`)}
      </p>
    {:else if invite.error === 'conflict'}<p class="warn">{t('link.friends.room_first')}</p>
    {:else if invite.error && invite.error !== 'pin_too_short'}<p class="warn">
        {t(`error.${invite.error}`)}
      </p>
    {:else}<p class="dim">{t('link.friends.about')}</p>{/if}
    <div class="act">
      {#if invite.error === 'conflict' && quiet}<Button href="/room">
          {t('link.friends.to_room')}
        </Button>{:else}<Button
          variant={quiet ? 'soft' : 'primary'}
          onclick={() => start()}
          busy={invite.busy}
        >
          <UserPlus size={20} />{failed ? t('common.retry') : t('link.friends.go')}
        </Button>{/if}<Button variant="ghost" href="/help/hosting">{t('link.friends.how')}</Button>
    </div>
  {/if}
</div>

<Sheet bind:open={ask} title={t('link.friends.need')} center>
  {#if tool}<p>{t('link.friends.need_hint', { name: tool.name })}</p>
    <dl>
      <dt>{t('link.friends.from')}</dt>
      <dd class="cut">{tool.homepage.replace('https://', '')}</dd>
      <dt>{t('link.friends.size')}</dt>
      <dd class="num">{Math.round(tool.bytes / 1e6)} MB</dd>
      <dt>{t('link.friends.license')}</dt>
      <dd>{tool.license}</dd>
    </dl>
    <p class="dim">{t('link.friends.through')}</p>{/if}
  {#snippet footer()}<Button variant="ghost" onclick={() => (ask = false)}>
      {t('common.cancel')}
    </Button><Button variant="primary" onclick={() => start(true)}>
      {t('link.friends.download')}
    </Button>{/snippet}
</Sheet>
<PinSheet
  bind:open={pin}
  title={t('link.friends.pin')}
  hint={t('link.friends.pin_hint')}
  ondone={() => start()}
/>

<style>
  .friends {
    display: grid;
    gap: 10px;
    max-width: 46ch;
  }
  p {
    font-size: var(--t-sm);
    text-wrap: pretty;
  }
  .warn {
    color: var(--warn);
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 4px;
  }
  .bar {
    height: 3px;
    border-radius: 2px;
    background: var(--fill-2);
    overflow: hidden;
  }
  .bar i {
    display: block;
    height: 100%;
    background: var(--accent);
    transition: width 0.3s;
  }
  .wait i {
    width: 30%;
    animation: slide 1.4s ease-in-out infinite alternate;
  }
  @keyframes slide {
    to {
      transform: translateX(233%);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .wait i {
      animation: none;
      width: 50%;
    }
  }
  dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 8px 24px;
    margin: 16px 0;
    padding: 14px 0;
    border-block: 1px solid var(--line);
  }
  dt {
    color: var(--ink-2);
  }
  dd {
    font-weight: 700;
  }
</style>
