<script lang="ts">
  import { toasts } from '@/lib/state/toast.svelte';
  let el = $state<HTMLElement>();
  // Move to the top layer again on a new message, so dialogs opened later do not cover it.
  $effect(() => {
    if (!toasts.items.length || !el?.showPopover) return;
    if (el.matches(':popover-open')) el.hidePopover();
    el.showPopover();
  });
</script>

<div popover="manual" bind:this={el} role="status" aria-live="polite">
  {#each toasts.items as x (x.id)}<p class={x.kind}>
      {x.text}{#if x.action}<button
          onclick={() => {
            x.action!.run();
            toasts.items = toasts.items.filter((y) => y.id !== x.id);
          }}
        >
          {x.action.label}
        </button>{/if}
    </p>{/each}
</div>

<style>
  /*
   * The stage uses --toast-bottom and --toast-size to clear the bottom button bar and enlarge text
   */
  div {
    position: fixed;
    inset: auto 0
      var(--toast-bottom, calc(max(var(--bar-h), var(--ordered, 0px) + var(--bar-h)) + 20px));
    font-size: var(--toast-size, inherit);
    margin: 0 auto;
    width: fit-content;
    max-width: calc(100vw - 32px);
    border: 0;
    padding: 0;
    background: none;
    color: inherit;
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    align-items: center;
    gap: 8px;
    pointer-events: none;
    overflow: visible;
  }
  /*
   * iOS can stretch the box taller than the screen: the message keeps its own height and sits at
   * the bottom, so text does not go off screen
   */
  p {
    flex: none;
    background: rgb(245 245 247 / 0.96);
    color: #0b0b0d;
    font-weight: 700;
    padding: 11px 20px;
    border-radius: 24px;
    animation: in 0.25s var(--ease);
    pointer-events: auto;
  }
  .bad {
    background: #ffb4a8;
  }
  button {
    padding: 10px 8px;
    margin: -10px -8px -10px 8px;
    min-width: 44px;
    text-decoration: underline;
    text-underline-offset: 3px;
    font-weight: 900;
  }
  @keyframes in {
    from {
      transform: translateY(14px);
      opacity: 0;
    }
  }
  @media (max-width: 759px) {
    div {
      bottom: var(
        --toast-bottom,
        max(
          calc(144px + var(--job-h, 0px) + env(safe-area-inset-bottom)),
          calc(var(--ordered, 0px) + 16px)
        )
      );
    }
  }
</style>
