<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { HTMLButtonAttributes } from 'svelte/elements';
  type Props = Omit<HTMLButtonAttributes, 'class'> & {
    variant?: 'primary' | 'soft' | 'ghost' | 'danger';
    href?: string;
    pressed?: boolean;
    busy?: boolean;
    wide?: boolean;
    children: Snippet;
  };
  let {
    variant = 'soft',
    href,
    pressed,
    busy = false,
    wide = false,
    disabled,
    children,
    ...rest
  }: Props = $props();
</script>

{#if href}<a
    data-skin="button"
    data-variant={variant}
    class={['b', variant, { wide }]}
    {href}
    {.../^https?:/.test(href) ? { target: '_blank', rel: 'noreferrer' } : {}}
  >
    {@render children()}
  </a>
{:else}<button
    type="button"
    data-skin="button"
    data-variant={variant}
    class={['b', variant, { wide, busy }]}
    disabled={disabled || busy}
    aria-pressed={pressed}
    aria-busy={busy || undefined}
    {...rest}
  >
    {@render children()}
  </button>{/if}

<style>
  .b {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    min-height: var(--ctl);
    padding: 0 calc(20px * var(--scale));
    border-radius: 99px;
    font-weight: 700;
    white-space: nowrap;
    transition:
      background 0.18s,
      color 0.18s,
      transform 0.18s var(--ease);
  }
  .b:active {
    transform: scale(0.97);
  }
  .b:focus-visible {
    border-radius: 99px;
  }
  .wide {
    width: 100%;
  }
  .primary {
    background: var(--accent);
    color: var(--on-accent);
  }
  .primary:hover {
    background: color-mix(in srgb, var(--accent) 85%, #000);
  }
  .soft {
    background: var(--fill-2);
  }
  .soft:hover {
    background: var(--fill-3);
  }
  .ghost {
    color: var(--ink-2);
  }
  .ghost:hover {
    color: var(--ink);
    background: var(--fill);
  }
  .danger {
    background: rgb(255 110 95 / 0.18);
    color: #ffb4a8;
  }
  .danger:hover {
    background: rgb(255 110 95 / 0.3);
  }
  .b[aria-pressed='true'] {
    background: var(--fill-3);
    color: var(--ink);
  }
  .b:disabled {
    opacity: 0.45;
    cursor: default;
    transform: none;
  }
  .busy {
    opacity: 0.7 !important;
  }
</style>
