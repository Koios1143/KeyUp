<script lang="ts">
  import { Check, Pipette } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import { CARD_COLORS, contrast } from './color';
  let { value = $bindable(), onchange }: { value: string; onchange?: (v: string) => void } =
    $props();
  const name = $props.id(),
    custom = $derived(!CARD_COLORS.includes(value)),
    ink = (c: string) => (contrast(c, '#0b0b0d') >= 4.5 ? '#0b0b0d' : '#fff');
</script>

<div role="radiogroup" aria-label={t('profile.login.color')}>
  {#each CARD_COLORS as c (c)}<label style:background={c} style:color={ink(c)}>
      <input
        class="sr"
        type="radio"
        {name}
        value={c}
        checked={value === c}
        aria-label={c}
        onchange={() => {
          value = c;
          onchange?.(c);
        }}
      />{#if value === c}<Check size={20} strokeWidth={3} />{/if}
    </label>{/each}
  <label
    class="own"
    style:background={custom ? value : undefined}
    style:color={custom ? ink(value) : undefined}
    title={t('profile.login.custom')}
  >
    <input
      type="color"
      {value}
      aria-label={t('profile.login.custom')}
      oninput={(e) => (value = e.currentTarget.value)}
      onchange={() => onchange?.(value)}
    /><Pipette size={18} />
  </label>
</div>

<style>
  div {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  label {
    position: relative;
    display: grid;
    place-items: center;
    width: calc(44px * var(--scale));
    height: calc(44px * var(--scale));
    border-radius: 12px;
    cursor: pointer;
    transition: transform 0.18s var(--ease);
  }
  label:hover {
    transform: scale(1.06);
  }
  label:has(:focus-visible) {
    outline: 2px solid #fff;
    outline-offset: 3px;
  }
  .own {
    background: var(--fill-2);
  }
  .own input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    opacity: 0;
    cursor: pointer;
  }
</style>
