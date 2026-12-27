<script lang="ts">
  import { ListMusic, Pause, Play, SkipForward } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import Cover from '@/lib/ui/Cover.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { party } from '@/pages/remote/party.svelte';
  import Queue from './Queue.svelte';
  import { router } from './router.svelte';

  let open = $state(false);
  let p = $state(0);
  const cur = $derived(room.current);
  /** History and undo remain available when the queue is empty. */
  const any = $derived(
    !!cur || room.queue.length > 0 || !!room.room?.history.length || !!room.room?.can_undo,
  );
  $effect(() => {
    void router.path;
    open = false;
  });
  // F8 or the gamepad's view button toggles the queue.
  function onkeydown(e: KeyboardEvent) {
    if (e.key !== 'F8') return;
    const top = document.querySelectorAll('dialog[open]').length;
    if (top > (open ? 1 : 0)) return;
    e.preventDefault();
    open = !open;
  }
  $effect(() => {
    if (!cur) return;
    const id = setInterval(() => {
      p = Math.min(1, room.position() / cur.song.duration_ms);
    }, 250);
    return () => clearInterval(id);
  });
</script>

<svelte:window {onkeydown} />

{#if any}
  <aside class="bar glass" data-skin="now-bar" aria-label={t('common.now_playing')}>
    <i style:transform="scaleX({cur ? p : 0})"></i>
    <a class="song" href={cur ? '/remote' : '/stage'}>
      {#if cur}<Cover song={cur.song} size={48} />{/if}
      <span>
        <b class="cut">{cur?.song.title ?? t('common.nothing_playing')}</b>
        <small class="cut">
          {cur
            ? cur.singers
                .map((s) => s.profile?.name)
                .filter(Boolean)
                .join(t('common.sep.and')) || cur.song.artist
            : room.queue.length
              ? `${t('common.up_next')}${t('common.sep.colon')}${(room.next ?? room.queue[0]).song.title}`
              : t('queue.empty')}
        </small>
      </span>
    </a>
    {#if cur}
      <IconButton
        disabled={!(room.transport?.playing ? party.can.adjust : party.can.play)}
        label={room.transport?.playing ? t('common.pause') : t('common.play')}
        onclick={() => room.send({ type: room.transport?.playing ? 'pause' : 'play' })}
      >
        {#if room.transport?.playing}<Pause fill="currentColor" />{:else}<Play
            fill="currentColor"
          />{/if}
      </IconButton>
      <span class="wide">
        <IconButton
          disabled={!party.can.disrupt}
          label={t('common.skip')}
          onclick={() => room.send({ type: 'skip' })}
        >
          <SkipForward />
        </IconButton>
      </span>
    {/if}
    <button
      class="q"
      aria-label={t('queue.open_n', { n: room.queue.length })}
      onclick={() => (open = true)}
    >
      <ListMusic size={22} /><span class="wide">{t('common.queue')}</span><b class="num">
        {room.queue.length}
      </b>
    </button>
  </aside>
{/if}
<Sheet bind:open title={t('common.queue')}><Queue /></Sheet>

<style>
  .bar {
    view-transition-name: now-bar;
    transition: translate 0.5s var(--ease);
    animation: rise 0.5s var(--ease);
  }
  @keyframes rise {
    from {
      translate: 0 100%;
    }
  }
  :global(.no-chrome) .bar {
    translate: 0 100%;
  }
  .bar {
    position: fixed;
    z-index: 20;
    inset: auto 0 var(--job-h, 0px);
    height: calc(var(--bar-h) - var(--job-h, 0px));
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 0 max(var(--gut), var(--k-room, 0px)) 0 var(--gut);
    border-width: 1px 0 0;
    box-shadow: none;
  }
  .bar i {
    position: absolute;
    left: 0;
    top: -1px;
    width: 100%;
    height: 2px;
    background: var(--accent);
    transform-origin: 0;
  }
  .song {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .song b,
  .song small {
    display: block;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .q {
    display: flex;
    align-items: center;
    gap: 10px;
    height: var(--ctl);
    padding: 0 16px;
    border-radius: 99px;
    font-weight: 700;
  }
  .q:hover {
    background: var(--fill);
  }
  @media (max-width: 759px) {
    .bar {
      inset: auto 8px calc(68px + var(--job-h, 0px) + env(safe-area-inset-bottom));
      height: 60px;
      padding: 0 6px 0 8px;
      border-width: 1px;
      border-radius: 12px;
      overflow: hidden;
      background: rgb(14 14 17 / max(0.9, var(--glass-alpha)));
    }
    .bar i {
      top: auto;
      bottom: 0;
    } /* On phones, the tabs already include the queue */
    .wide,
    .q {
      display: none;
    }
  }
</style>
