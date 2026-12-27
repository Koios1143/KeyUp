<script lang="ts">
  import type { HTMLInputAttributes } from 'svelte/elements';
  type Props = Omit<HTMLInputAttributes, 'class' | 'value'> & {
    value?: string;
    label: string;
    hint?: string;
    error?: string | null;
  };
  let { value = $bindable(''), label, hint, error, ...rest }: Props = $props();
  const id = $props.id();
</script>

<div>
  <label for={id}>{label}</label><input
    {id}
    bind:value
    aria-invalid={!!error}
    aria-describedby={hint || error ? `${id}-h` : undefined}
    {...rest}
  />{#if error || hint}<small id="{id}-h" class={{ error }} role={error ? 'alert' : undefined}>
      {error || hint}
    </small>{/if}
</div>

<style>
  div {
    display: grid;
    gap: 6px;
  }
  label {
    font-weight: 700;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .error {
    color: var(--bad);
  }
  input {
    min-height: 48px;
    padding: 0 16px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--fill);
    caret-color: var(--accent);
  }
  input:focus {
    outline: 0;
    border-color: rgb(255 255 255 / 0.6);
  }
  input[aria-invalid='true'] {
    border-color: var(--bad);
  }
  input::placeholder {
    color: var(--ink-3);
  }
</style>
