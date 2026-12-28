<script lang="ts">
  import { t } from '@/lib/i18n';
  import type { Kind } from '@/lib/take/settings';
  let {
    value,
    hints,
    onchange,
  }: {
    value: Kind;
    /** What the whole song and the clip currently look like */
    hints: Record<'song' | 'clip', string>;
    onchange: (k: Kind) => void;
  } = $props();
  const list = $derived([
      ['song', t('take.song'), hints.song],
      ['clip', t('take.clip'), hints.clip],
      ['sound', t('take.only'), t('take.only_hint')],
    ] as [Kind, string, string][]),
    name = $props.id();
</script>

<div role="radiogroup" aria-label={t('take.kind')}>
  {#each list as [k, label, hint] (k)}<label class={{ on: value === k }}>
      <input
        class="sr"
        type="radio"
        {name}
        value={k}
        checked={value === k}
        onchange={() => onchange(k)}
      /><b>{label}</b><small>{hint}</small>
    </label>{/each}
</div>

<style>
  div {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 2px;
    padding: 3px;
    border-radius: 16px;
    background: var(--fill);
  }
  label {
    position: relative;
    display: grid;
    align-content: center;
    justify-items: center;
    min-height: calc(58px * var(--scale));
    padding: 6px 4px;
    border-radius: 13px;
    color: var(--ink-2);
    text-align: center;
    cursor: pointer;
    transition: background 0.18s;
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
  b {
    font-weight: 700;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
</style>
