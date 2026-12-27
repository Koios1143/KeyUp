<script lang="ts">
  import type { Snippet } from 'svelte';
  import { hint, label, type ItemId } from './sections';
  /**
   * One setting: name and description on the left, control on the right. `stack` puts the control
   * below at full width.
   */
  let {
    id,
    stack = false,
    note,
    children,
  }: { id: ItemId; stack?: boolean; note?: string | null; children?: Snippet } = $props();
</script>

<div
  class={['row', { stack }]}
  id="s-{id}"
  role="group"
  aria-labelledby="l-{id}"
  aria-describedby="h-{id}"
>
  <div class="txt">
    <b id="l-{id}">{label(id)}</b><small id="h-{id}">{hint(id)}</small>{#if note}<small
        class="note"
      >
        {note}
      </small>{/if}
  </div>
  {#if children}<div class="ctl">{@render children()}</div>{/if}
</div>

<style>
  .row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 10px 32px;
    padding: 14px 0;
  }
  .stack {
    grid-template-columns: minmax(0, 1fr);
  }
  b,
  small {
    display: block;
  }
  b {
    font-weight: 700;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
    max-width: 60ch;
    text-wrap: pretty;
  }
  .note {
    color: var(--warn);
    margin-top: 4px;
  }
  .ctl {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    justify-content: flex-end;
    max-width: calc(420px * var(--scale));
  }
  .stack .ctl {
    justify-content: stretch;
    max-width: none;
    display: block;
  }
  @media (min-width: 760px) and (max-width: 1000px) {
    .ctl :global(.s) {
      width: 210px;
    }
  }
  @media (max-width: 759px) {
    .row {
      grid-template-columns: minmax(0, 1fr);
    }
    .ctl {
      justify-content: flex-start;
      max-width: none;
    }
  }
</style>
