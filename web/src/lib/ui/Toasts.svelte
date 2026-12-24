<script lang="ts">
  import { toasts } from '@/lib/state/toast.svelte';
  let el = $state<HTMLElement>();
  // 有新訊息時重新移到最上層，才不會被後來開啟的對話框蓋住。
  $effect(() => { if (!toasts.items.length || !el?.showPopover) return; if (el.matches(':popover-open')) el.hidePopover(); el.showPopover(); });
</script>

<div popover="manual" bind:this={el} role="status" aria-live="polite">
  {#each toasts.items as x (x.id)}<p class={x.kind}>{x.text}{#if x.action}<button onclick={() => { x.action!.run(); toasts.items = toasts.items.filter((y) => y.id !== x.id); }}>{x.action.label}</button>{/if}</p>{/each}
</div>

<style>
  div { position: fixed; inset: auto 0 calc(var(--bar-h) + 20px); margin: 0 auto; width: fit-content; max-width: calc(100vw - 32px); border: 0; padding: 0; background: none; color: inherit; display: grid; gap: 8px; justify-items: center; pointer-events: none; overflow: visible; }
  p { background: rgb(245 245 247 / .96); color: #0b0b0d; font-weight: 700; padding: 11px 20px; border-radius: 24px; animation: in .25s var(--ease); pointer-events: auto; } .bad { background: #ffb4a8; } button { padding: 10px 8px; margin: -10px -8px -10px 8px; min-width: 44px; text-decoration: underline; text-underline-offset: 3px; font-weight: 900; }
  @keyframes in { from { transform: translateY(14px); opacity: 0; } } @media (max-width: 759px) { div { bottom: calc(144px + env(safe-area-inset-bottom)); } }
</style>
