<script lang="ts">
  import { X } from '@lucide/svelte';
  import type { Snippet } from 'svelte';
  import { t } from '@/lib/i18n';
  import IconButton from './IconButton.svelte';
  /**
   * A right-side panel on desktop and a bottom sheet on phones. `center` makes it a centered
   * dialog.
   */
  let {
    open = $bindable(false),
    title,
    center = false,
    children,
    footer,
  }: {
    open?: boolean;
    title: string;
    center?: boolean;
    children: Snippet;
    footer?: Snippet;
  } = $props();
  let el = $state<HTMLDialogElement>(),
    shown = $state(false);
  // The close event arrives a little later; if reopened in the meantime, it must not be closed
  // again.
  // Expands from the pressed button; on close the content stays until the animation ends, without
  // making actions wait.
  $effect(() => {
    if (open) {
      shown = true;
      if (el && !el.open) {
        const a = document.activeElement?.getBoundingClientRect();
        el.showModal();
        if (a?.width && a.width < innerWidth / 2)
          el.style.transformOrigin = `${a.left + a.width / 2 - el.offsetLeft}px ${a.top + a.height / 2 - el.offsetTop}px`;
      }
      return;
    }
    if (el?.open) el.close();
    const id = setTimeout(() => (shown = false), 200);
    return () => clearTimeout(id);
  });
</script>

<dialog
  bind:this={el}
  class={['glass', { center }]}
  aria-label={title}
  onclose={() => {
    if (!el?.open) open = false;
  }}
  onclick={(e) => {
    if (e.target === el) open = false;
  }}
>
  {#if open || shown}<div class="in">
      <header>
        <h2>{title}</h2>
        <IconButton label={t('common.close')} onclick={() => (open = false)}><X /></IconButton>
      </header>
      <div class="body">{@render children()}</div>
      {#if footer}<footer>{@render footer()}</footer>{/if}
    </div>{/if}
</dialog>

<style>
  dialog {
    color: inherit;
    padding: 0;
    margin: 12px 12px 12px auto;
    width: min(max(460px, calc(460px * var(--scale))), calc(100vw - 24px));
    height: calc(100dvh - 24px);
    max-height: none;
    border-radius: var(--radius-lg);
    overflow: hidden;
  }
  dialog {
    --away: translateX(32px) scale(0.97);
    opacity: 0;
    transform: var(--away);
    transition:
      opacity 0.16s,
      transform 0.16s ease-in,
      display 0.16s allow-discrete,
      overlay 0.16s allow-discrete;
  }
  dialog[open] {
    opacity: 1;
    transform: none;
    transition:
      opacity 0.2s,
      transform 0.28s var(--ease),
      display 0.28s allow-discrete,
      overlay 0.28s allow-discrete;
  }
  @starting-style {
    dialog[open] {
      opacity: 0;
      transform: var(--away);
    }
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0);
    transition:
      background 0.2s,
      display 0.2s allow-discrete,
      overlay 0.2s allow-discrete;
  }
  dialog[open]::backdrop {
    background: rgb(0 0 0 / 0.45);
  }
  @starting-style {
    dialog[open]::backdrop {
      background: rgb(0 0 0 / 0);
    }
  }
  .in {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 14px 12px 8px 24px;
  }
  .body {
    flex: 1;
    overflow: auto;
    padding: 4px 24px 24px;
  }
  footer {
    padding: 14px 24px 20px;
    display: flex;
    gap: 10px;
    justify-content: flex-end;
    border-top: 1px solid var(--line);
  }
  .center {
    margin: auto;
    height: fit-content;
    max-height: calc(100dvh - 48px);
  }
  dialog.center {
    --away: scale(0.9);
  }
  .center .in {
    height: auto;
    max-height: calc(100dvh - 48px);
  }
  .center .body {
    flex: 0 1 auto;
    min-height: 0;
  }
  /*
   * When height is set by content, percentage heights cannot be used inside: iOS computes them as
   * 0, leaving only the background.
   */
  @media (max-width: 759px) {
    dialog,
    .center {
      margin: auto 0 0;
      width: 100vw;
      max-width: none;
      height: fit-content;
      max-height: 86dvh;
      border-radius: var(--radius-lg) var(--radius-lg) 0 0;
      border-width: 1px 0 0;
    }
    dialog,
    dialog.center {
      --away: translateY(60px);
    }
    .in,
    .center .in {
      height: auto;
      max-height: 86dvh;
    }
    .body {
      flex: 0 1 auto;
      min-height: 0;
      padding-bottom: calc(24px + env(safe-area-inset-bottom));
    }
  }
</style>
