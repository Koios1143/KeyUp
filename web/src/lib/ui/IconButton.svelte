<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { HTMLButtonAttributes } from 'svelte/elements';
  type Props = Omit<HTMLButtonAttributes, 'class'> & {
    label: string;
    pressed?: boolean;
    solid?: boolean;
    children: Snippet;
  };
  let { label, pressed, solid = false, children, ...rest }: Props = $props();
</script>

<button
  type="button"
  data-skin="icon-button"
  class={{ solid }}
  aria-label={label}
  title={label}
  aria-pressed={pressed}
  {...rest}
>
  {@render children()}
</button>

<style>
  button {
    display: grid;
    place-items: center;
    width: var(--ctl);
    height: var(--ctl);
    border-radius: 50%;
    flex: none;
    transition:
      background 0.18s,
      transform 0.18s var(--ease);
  }
  button:hover {
    background: var(--fill-2);
  }
  button:active {
    transform: scale(0.94);
  }
  button:focus-visible {
    border-radius: 50%;
  }
  button[aria-pressed='true'] {
    background: var(--fill-3);
  }
  button:disabled {
    opacity: 0.35;
    cursor: default;
    background: none;
  }
  .solid {
    background: var(--accent);
    color: var(--on-accent);
  }
  .solid:hover {
    background: color-mix(in srgb, var(--accent) 85%, #000);
  }
</style>
