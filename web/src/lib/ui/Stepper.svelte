<script lang="ts">
  import { Minus, Plus } from '@lucide/svelte';
  let {
    value = $bindable(0),
    min,
    max,
    step = 1,
    label,
    format = String,
    onchange,
  }: {
    value?: number;
    min: number;
    max: number;
    step?: number;
    label: string;
    format?: (v: number) => string;
    onchange?: (v: number) => void;
  } = $props();
  function add(d: number) {
    const v = Math.min(max, Math.max(min, Math.round((value + d * step) * 1000) / 1000));
    if (v !== value) {
      value = v;
      onchange?.(v);
    }
  }
</script>

<div role="group" aria-label={label}>
  <button type="button" aria-label="{label} −" disabled={value <= min} onclick={() => add(-1)}>
    <Minus size={20} />
  </button>
  <output class="num">{format(value)}</output>
  <button type="button" aria-label="{label} +" disabled={value >= max} onclick={() => add(1)}>
    <Plus size={20} />
  </button>
</div>

<style>
  div {
    display: inline-flex;
    align-items: center;
    justify-content: space-between;
    border-radius: 99px;
    background: var(--fill);
  }
  output {
    min-width: 58px;
    text-align: center;
    font-weight: 700;
    white-space: nowrap;
  }
  button {
    display: grid;
    place-items: center;
    width: var(--ctl);
    height: var(--ctl);
    border-radius: 50%;
  }
  button:hover {
    background: var(--fill-2);
  }
  button:disabled {
    opacity: 0.35;
    background: none;
    cursor: default;
  }
</style>
