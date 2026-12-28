<script lang="ts">
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import Row from './Row.svelte';
  import { label, type ItemId } from './sections';
  /**
   * Text setting. Saves on leaving the field or pressing Enter; with `confirm` true, "Apply" must
   * be pressed.
   */
  let {
    id,
    value,
    placeholder,
    confirm = false,
    note,
    inputmode,
    check,
    onsave,
  }: {
    id: ItemId;
    value: string;
    placeholder?: string;
    confirm?: boolean;
    note?: string | null;
    inputmode?: 'url' | 'numeric' | 'text';
    check?: (v: string) => string | null;
    onsave: (v: string) => Promise<boolean> | void;
  } = $props();
  let draft = $derived(value),
    error = $state<string | null>(null),
    busy = $state(false);
  const dirty = $derived(draft.trim() !== value);
  async function commit() {
    if (!dirty || busy) return;
    error = check?.(draft.trim()) ?? null;
    if (error) return;
    busy = true;
    const ok = await onsave(draft.trim());
    busy = false;
    if (ok === false && !confirm) draft = value;
  }
</script>

<Row {id} stack {note}>
  <div class="line">
    <input
      bind:value={draft}
      {placeholder}
      {inputmode}
      aria-label={label(id)}
      aria-invalid={!!error}
      spellcheck="false"
      autocomplete="off"
      autocapitalize="off"
      onkeydown={(e) => {
        if (e.key === 'Enter' && !e.isComposing) commit();
        else if (e.key === 'Escape') {
          draft = value;
          error = null;
        }
      }}
      onblur={() => {
        if (!confirm) commit();
      }}
    />
    {#if confirm && dirty}<Button variant="primary" {busy} onclick={commit}>
        {t('settings.apply')}
      </Button>{/if}
  </div>
  {#if error}<small role="alert">{error}</small>{/if}
</Row>

<style>
  .line {
    display: flex;
    gap: 10px;
  }
  input {
    flex: 1;
    max-width: calc(560px * var(--scale));
    min-height: var(--ctl);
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
  small {
    display: block;
    margin-top: 6px;
    font-size: var(--t-xs);
    color: var(--bad);
  }
</style>
