<script lang="ts" generics="T extends string">
  import { ChevronDown } from '@lucide/svelte';
  import { tick } from 'svelte';
  let {
    value,
    options,
    label,
    disabled = false,
    onchange,
  }: {
    value: T;
    options: { value: T; label: string; disabled?: boolean }[];
    label: string;
    disabled?: boolean;
    onchange: (v: T) => void;
  } = $props();
</script>

<span class="p">
  <select
    aria-label={label}
    {disabled}
    {value}
    onchange={async (e) => {
      const el = e.currentTarget;
      onchange(el.value as T);
      await tick();
      el.value = value;
    }}
  >
    {#each options as o (o.value)}<option value={o.value} disabled={o.disabled}>
        {o.label}
      </option>{/each}
  </select><ChevronDown size={18} />
</span>

<style>
  .p {
    position: relative;
    display: inline-grid;
    max-width: 100%;
    align-items: center;
  }
  .p :global(svg) {
    position: absolute;
    right: 14px;
    pointer-events: none;
  }
  select {
    appearance: none;
    max-width: 100%;
    min-height: var(--ctl);
    padding: 0 42px 0 18px;
    border: 0;
    border-radius: 99px;
    background: var(--fill-2);
    font-weight: 700;
    cursor: pointer;
    text-overflow: ellipsis;
  }
  select:hover {
    background: var(--fill-3);
  }
  select:focus-visible {
    border-radius: 99px;
  }
  select:disabled {
    opacity: 0.45;
    cursor: default;
  }
</style>
