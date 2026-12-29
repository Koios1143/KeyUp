<script lang="ts">
  import { X } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import { canKeep } from '@/pages/import/allowed';
  import { go, router } from '@/app/router.svelte';
  import { guests } from './guests.svelte';
  import KeepToggle from './KeepToggle.svelte';
  import { ordered } from './ordered.svelte';
  import { peopleOf } from './queue';
  import { minsOf } from './spots';
  import { queue } from './state.svelte';

  /** How long before it closes by itself when untouched. */
  const STAY = 10_000;
  const q = $derived(ordered.item),
    at = $derived(q ? room.queue.findIndex((x) => x.id === q.id) + 1 : 0),
    job = $derived(q ? queue.jobOf(q) : undefined),
    mins = $derived(q?.job_id ? minsOf(job?.eta_ms) : undefined);
  const keeps = $derived(!!q?.song.temporary && canKeep()),
    always = $derived(!!room.room?.party?.keep_requests);
  /** Choosing who sings is needed only when others are in the room. */
  const others = $derived(
    !!session.me &&
      !!q &&
      !queue.can.edit(q) &&
      peopleOf(room.room, [], guests.allowed ? guests.list : []).length > 1,
  );
  let box = $state<HTMLElement>(),
    held = $state(false),
    touched = $state(0);

  $effect(() => {
    void [ordered.turn, room.queue];
    ordered.settle();
    if (!ordered.waiting) return;
    const id = setTimeout(() => ordered.settle(), 10_100);
    return () => clearTimeout(id);
  });
  $effect(() => (q ? queue.watch() : undefined));
  $effect(() => {
    void [ordered.turn, touched];
    if (!q || held) return;
    const id = setTimeout(() => ordered.close(), STAY);
    return () => clearTimeout(id);
  });
  // Do not follow after changing pages: the song is already visible in the queue and on the stage.
  let path = router.path;
  $effect(() => {
    if (router.path !== path) {
      path = router.path;
      ordered.close();
    }
  });
  // The toast and the player bar make room, so they do not overlap.
  $effect(() => {
    const el = box;
    if (!el) return;
    const st = document.documentElement.style,
      fit = () => st.setProperty('--ordered', `${el.offsetHeight}px`),
      o = new ResizeObserver(fit);
    fit();
    o.observe(el);
    return () => {
      o.disconnect();
      st.removeProperty('--ordered');
    };
  });
  const inside = (e: FocusEvent) => box?.contains(e.relatedTarget as Node | null);
  function cancel() {
    const x = q;
    if (!x) return;
    ordered.close();
    queue.remove(x.id);
    toast(t('queue.removed', { title: x.song.title }));
  }
</script>

{#if q}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <section
    bind:this={box}
    class="glass"
    aria-label={q.song.title}
    onpointerenter={(e) => {
      if (e.pointerType === 'mouse') held = true;
    }}
    onpointerleave={() => (held = false)}
    onpointerdown={() => touched++}
    onfocusin={(e) => {
      if ((e.target as HTMLElement).matches(':focus-visible')) held = true;
    }}
    onfocusout={(e) => {
      if (!inside(e)) held = false;
    }}
  >
    <header>
      <div role="status">
        <h2>{at === 1 ? t('order.placed_next') : t('order.placed', { n: at })}</h2>
        <p class="cut">{q.song.title}</p>
      </div>
      <IconButton label={t('common.close')} onclick={() => ordered.close()}>
        <X size={22} />
      </IconButton>
    </header>
    {#if q.job_id}<p>{mins ? t('order.soon', { n: mins }) : t('order.later')}</p>{/if}
    {#if keeps}{#if always}<p>{t('order.kept')}</p>{:else}<div class="keep">
          <KeepToggle {q} />
        </div>{/if}{/if}
    <div class="act">
      {#if !queue.can.reorder && at > 1}<Button onclick={() => queue.move(q!.id, 0)}>
          {t('order.to_next')}
        </Button>{/if}
      {#if others}<Button
          onclick={() => {
            const id = q!.id;
            ordered.close();
            go(`/queue?item=${encodeURIComponent(id)}`);
          }}
        >
          {t('order.cast')}
        </Button>{/if}
      <Button variant="ghost" onclick={cancel}>{t('common.cancel')}</Button>
    </div>
  </section>
{/if}

<style>
  section {
    position: fixed;
    z-index: 22;
    left: 50%;
    bottom: calc(var(--bar-h) + 16px);
    width: min(calc(460px * var(--scale)), calc(100vw - 32px));
    translate: -50% 0;
    padding: 16px 20px 18px 24px;
    border-radius: var(--radius-lg);
    background: rgb(17 17 20 / max(0.94, var(--glass-alpha)));
    animation: up 0.32s var(--ease);
  }
  @keyframes up {
    from {
      transform: translateY(40px);
      opacity: 0;
    }
  }
  header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    margin-right: -8px;
  }
  header div {
    min-width: 0;
  }
  h2 {
    font-size: var(--t-lg);
    line-height: 1.4;
  }
  header p {
    color: var(--ink-2);
    font-size: var(--t-sm);
  }
  section > p {
    margin-top: 8px;
    color: var(--ink-2);
    font-size: var(--t-sm);
  }
  .keep {
    margin-top: 10px;
    padding-top: 8px;
    border-top: 1px solid var(--line);
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin-top: 14px;
  }
  @media (max-width: 759px) {
    section {
      left: 0;
      bottom: 0;
      width: 100vw;
      translate: none;
      padding: 18px var(--gut) calc(18px + env(safe-area-inset-bottom));
      border-radius: var(--radius-lg) var(--radius-lg) 0 0;
      border-width: 1px 0 0;
      animation-name: rise;
    }
    @keyframes rise {
      from {
        transform: translateY(100%);
      }
    }
    .act > :global(*) {
      flex: 1 0 auto;
    }
  }
</style>
