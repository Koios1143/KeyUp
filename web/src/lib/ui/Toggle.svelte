<script lang="ts">
  let {
    checked = $bindable(false),
    label,
    hint,
    disabled = false,
    onchange,
  }: {
    checked?: boolean;
    label: string;
    hint?: string;
    disabled?: boolean;
    onchange?: (v: boolean) => void;
  } = $props();
</script>

<label class={{ off: disabled }}>
  <span>
    <b>{label}</b>{#if hint}<small>{hint}</small>{/if}
  </span><input
    type="checkbox"
    role="switch"
    bind:checked
    {disabled}
    onchange={() => onchange?.(checked)}
  />
</label>

<style>
  label {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
    padding: 12px 0;
    cursor: pointer;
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
  .off {
    opacity: 0.45;
    cursor: default;
  }
  input {
    appearance: none;
    position: relative;
    flex: none;
    width: 50px;
    height: 30px;
    margin: 0;
    border-radius: 15px;
    background: var(--fill-3);
    cursor: inherit;
    transition: background 0.18s;
  }
  input::after {
    content: '';
    position: absolute;
    left: 3px;
    top: 3px;
    width: 24px;
    height: 24px;
    border-radius: 50%;
    background: #fff;
    transition: transform 0.2s var(--ease);
  }
  input:checked {
    background: var(--accent);
  }
  input:checked::after {
    transform: translateX(20px);
    background: var(--on-accent);
  }
</style>
