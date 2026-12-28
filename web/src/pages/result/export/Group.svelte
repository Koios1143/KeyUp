<script lang="ts">
  import { ChevronDown } from '@lucide/svelte';
  import type { Snippet } from 'svelte';
  /** A collapsible group of settings; when collapsed, the current choice is shown on the right. */
  let {
    title,
    note = '',
    open = $bindable(false),
    children,
  }: { title: string; note?: string; open?: boolean; children: Snippet } = $props();
</script>

<details bind:open>
  <summary><b>{title}</b><small class="cut">{note}</small><ChevronDown size={20} /></summary>
  <div>{@render children()}</div>
</details>

<style>
  details {
    border-top: 1px solid var(--line);
  }
  summary {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: calc(54px * var(--scale));
    cursor: pointer;
    list-style: none;
  }
  summary::-webkit-details-marker {
    display: none;
  }
  b {
    font-weight: 700;
  }
  small {
    flex: 1;
    min-width: 0;
    text-align: right;
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  summary > :global(svg) {
    flex: none;
    color: var(--ink-2);
    transition: transform 0.18s var(--ease);
  }
  details[open] > summary > :global(svg) {
    transform: rotate(180deg);
  }
  summary:hover > :global(svg) {
    color: var(--ink);
  }
  div {
    padding: 4px 0 22px;
  }
</style>
