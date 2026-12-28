<script lang="ts">
  import { onDestroy } from 'svelte';
  import { t } from '@/lib/i18n';
  import { REACTION_IDS, REACTIONS, type ReactionId } from '@/lib/rtc/reactions';
  import { motion } from '@/lib/ui/motion';
  import { tick } from './haptic';
  /** Reactions sent to the stage. Tap to send one, hold to send continuously. */
  let {
    why = null,
    onsend,
    onblocked,
  }: {
    /** Why it cannot be sent */
    why?: string | null;
    onsend: (id: ReactionId) => void;
    onblocked: (why: string) => void;
  } = $props();
  const HOLD = 320,
    EVERY = 130;
  let held = $state<ReactionId | null>(null),
    timer: ReturnType<typeof setTimeout> | undefined;
  function send(id: ReactionId, el: HTMLElement) {
    if (why) {
      stop();
      onblocked(why);
      return;
    }
    tick();
    onsend(id);
    if (motion() !== 'full') return;
    // Show on the phone too that it was sent: fly it a short way up from the button.
    const img = document.createElement('img'),
      dx = (Math.random() - 0.5) * 54;
    img.src = REACTIONS[id].still;
    img.alt = '';
    img.className = 'fly';
    el.append(img);
    img
      .animate(
        [
          { transform: 'translateY(0) scale(.8)', opacity: 1 },
          { transform: `translate(${dx * 0.6}px, -58px) scale(1.12)`, opacity: 1, offset: 0.45 },
          { transform: `translate(${dx}px, -120px) scale(.7)`, opacity: 0 },
        ],
        { duration: 720, easing: 'cubic-bezier(.2, .7, .4, 1)' },
      )
      .finished.then(
        () => img.remove(),
        () => img.remove(),
      );
  }
  function down(e: PointerEvent, id: ReactionId) {
    if (e.button) return;
    const el = e.currentTarget as HTMLElement;
    stop();
    held = id;
    send(id, el);
    const again = () => {
      send(id, el);
      if (held) timer = setTimeout(again, EVERY);
    };
    if (!why) timer = setTimeout(again, HOLD);
  }
  function stop() {
    clearTimeout(timer);
    held = null;
  }
  onDestroy(stop);
</script>

<svelte:window onpointerup={stop} onpointercancel={stop} onblur={stop} />
<div class="set" role="group" aria-label={t('remote.react')}>
  {#each REACTION_IDS as id (id)}<button
      type="button"
      class={{ held: held === id }}
      aria-label={t(`remote.reaction.${id}`)}
      title={t(`remote.reaction.${id}`)}
      aria-disabled={!!why}
      onpointerdown={(e) => down(e, id)}
      oncontextmenu={(e) => e.preventDefault()}
      onclick={(e) => {
        if (e.detail === 0) send(id, e.currentTarget);
      }}
    >
      <img
        src={held === id && motion() === 'full' ? REACTIONS[id].src : REACTIONS[id].still}
        alt=""
        draggable="false"
      />
    </button>{/each}
</div>

<style>
  .set {
    flex: 1;
    display: flex;
    justify-content: space-between;
    max-width: 340px;
    min-width: 0;
  }
  button {
    position: relative;
    flex: 0 1 48px;
    min-width: 0;
    height: 48px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    touch-action: manipulation;
    user-select: none;
    -webkit-user-select: none;
    -webkit-touch-callout: none;
  }
  button > img {
    width: 32px;
    height: 32px;
    pointer-events: none;
    transition: transform 0.16s var(--ease);
  }
  button:hover > img {
    transform: scale(1.12);
  }
  .held > img:first-child {
    transform: scale(1.28) translateY(-3px);
  }
  button[aria-disabled='true'] {
    opacity: 0.35;
  }
  button > :global(.fly) {
    position: absolute;
    inset: 8px;
    width: 32px;
    height: 32px;
    z-index: 3;
    pointer-events: none;
  }
</style>
