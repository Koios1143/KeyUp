<script lang="ts" generics="T extends string">
  let {
    value = $bindable(),
    options,
    label,
    onchange,
  }: {
    value: T;
    options: { value: T; label: string }[];
    label: string;
    onchange?: (v: T) => void;
  } = $props();
  const name = $props.id();
</script>

<div role="radiogroup" aria-label={label}>
  {#each options as o (o.value)}
    <label class={{ on: value === o.value }}>
      <input
        class="sr"
        type="radio"
        {name}
        value={o.value}
        bind:group={value}
        onchange={() => onchange?.(o.value)}
      />{o.label}
    </label>
  {/each}
</div>

<style>
  div {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 2px;
    padding: 3px;
    border-radius: 24px;
    background: var(--fill);
  }
  label {
    position: relative;
    display: grid;
    place-items: center;
    min-height: calc(var(--ctl) - 6px);
    padding: 0 16px;
    border-radius: 99px;
    font-weight: 700;
    color: var(--ink-2);
    cursor: pointer;
    white-space: nowrap;
    transition: background 0.18s;
  }
  label::after {
    content: '';
    position: absolute;
    inset: -3px 0;
  }
  label:hover {
    color: var(--ink);
  }
  .on {
    background: var(--fill-3);
    color: var(--ink);
  }
  label:has(:focus-visible) {
    outline: 2px solid #fff;
    outline-offset: 2px;
  }
</style>
