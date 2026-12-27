<script lang="ts" generics="T extends string">
  import { tick, type Snippet } from 'svelte';
  /** Single-choice list with descriptions. */
  let {
    value,
    options,
    label,
    onchange,
    extra,
  }: {
    value: T | null;
    options: {
      value: T;
      label: string;
      hint: string;
      tag?: string;
      /** Why it cannot be selected */
      blocked?: string | null;
    }[];
    label: string;
    onchange: (v: T) => void;
    extra?: Snippet<[T]>;
  } = $props();
  const name = $props.id();
  let root = $state<HTMLElement>();
  /**
   * While the parent has not accepted the new value (for example it asks first), the selection
   * follows `value`.
   */
  async function pick(v: T) {
    onchange(v);
    await tick();
    root?.querySelectorAll('input').forEach((x) => (x.checked = x.value === value));
  }
</script>

<div bind:this={root} role="radiogroup" aria-label={label}>
  {#each options as o (o.value)}
    <label class={{ on: value === o.value, no: o.blocked }}>
      <input
        type="radio"
        {name}
        disabled={!!o.blocked}
        value={o.value}
        checked={value === o.value}
        onchange={() => pick(o.value)}
      /><span>
        <b>
          {o.label}{#if o.tag}<em>{o.tag}</em>{/if}
        </b><small>{o.hint}</small>{#if o.blocked}<small class="why">
            {o.blocked}
          </small>{/if}{#if extra}{@render extra(o.value)}{/if}
      </span>
    </label>
  {/each}
</div>

<style>
  div {
    display: grid;
    gap: 2px;
    margin: 0 -14px;
  }
  label {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 14px;
    padding: 12px 14px;
    border-radius: 12px;
    cursor: pointer;
    transition: background 0.18s;
  }
  label:hover {
    background: var(--fill);
  }
  .on {
    background: var(--fill);
  }
  .no {
    cursor: default;
  }
  .no:hover {
    background: none;
  }
  .no b,
  .no input {
    opacity: 0.5;
  }
  .no input {
    cursor: default;
  }
  .why {
    color: var(--warn);
  }
  label:has(:focus-visible) {
    outline: 2px solid #fff;
    outline-offset: -2px;
  }
  input {
    appearance: none;
    width: 22px;
    height: 22px;
    margin: 1px 0 0;
    border-radius: 50%;
    border: 2px solid var(--ink-3);
    cursor: pointer;
    outline: 0;
  }
  input:checked {
    border: 7px solid var(--accent);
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
  }
  em {
    font-style: normal;
    font-weight: 500;
    font-size: var(--t-xs);
    color: var(--ink);
    margin-left: 10px;
  }
</style>
