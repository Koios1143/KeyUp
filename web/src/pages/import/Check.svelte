<script lang="ts" module>
  export type CheckRow<K> = {
    key: K;
    title: string;
    sub?: string;
    /** undefined: this kind of list has no thumbnails */
    thumb?: string | null;
    time?: number | null;
    tag?: string;
    bad?: string;
    disabled?: boolean;
  };
</script>

<script lang="ts" generics="K extends string | number">
  import type { Snippet } from 'svelte';
  import { t } from '@/lib/i18n';
  import { clock } from '@/lib/ui/format';
  /**
   * A song list that supports select all. With many rows it scrolls within its own area, so the
   * action buttons are not pushed away.
   */
  let {
    rows,
    picked,
    onpick,
    summary,
    disabled = false,
    label,
    extra,
  }: {
    rows: CheckRow<K>[];
    picked: Set<K>;
    onpick: (s: Set<K>) => void;
    summary: Snippet;
    disabled?: boolean;
    label: string;
    /** Controls on the right of each row that are not part of the selection */
    extra?: Snippet<[CheckRow<K>]>;
  } = $props();
  const can = $derived(rows.filter((r) => !r.disabled)),
    on = $derived(can.filter((r) => picked.has(r.key)).length),
    every = $derived(can.length > 0 && on === can.length);
  let last: number | null = null;
  /** Hold Shift to select a range at once. */
  function pick(i: number, v: boolean, range: boolean) {
    const s = new Set(picked),
      [a, b] = range && last !== null ? [Math.min(last, i), Math.max(last, i)] : [i, i];
    for (const r of rows.slice(a, b + 1))
      if (!r.disabled) {
        if (v) s.add(r.key);
        else s.delete(r.key);
      }
    last = i;
    onpick(s);
  }
  const bad = (e: Event) => ((e.currentTarget as HTMLElement).style.visibility = 'hidden');
</script>

<div class="top">
  <label>
    <input
      type="checkbox"
      checked={every}
      indeterminate={on > 0 && !every}
      disabled={disabled || !can.length}
      onchange={() => onpick(every ? new Set() : new Set(can.map((r) => r.key)))}
    />{t('import.batch.all')}
  </label>
  <p class="num" role="status">{@render summary()}</p>
</div>
<ul aria-label={label}>
  {#each rows as r, i (r.key)}
    <li>
      <label class={{ off: r.disabled }}>
        <input
          type="checkbox"
          checked={!r.disabled && picked.has(r.key)}
          disabled={disabled || r.disabled}
          onclick={(e) => pick(i, e.currentTarget.checked, e.shiftKey)}
        />
        {#if r.thumb !== undefined}<span class="pic">
            {#if r.thumb}<img
                src={r.thumb}
                alt=""
                loading="lazy"
                referrerpolicy="no-referrer"
                onerror={bad}
              />{/if}
          </span>{/if}
        <span class="tx">
          <b title={r.title}>{r.title}</b>{#if r.sub}<small class="cut">
              {r.sub}
            </small>{/if}{#if r.bad}<small class="err">{r.bad}</small>{/if}
        </span>
        <span class="end num">
          {#if r.tag}<small>{r.tag}</small>{/if}{#if r.time}{clock(r.time)}{/if}
        </span>
      </label>{#if extra}{@render extra(r)}{/if}
    </li>
  {/each}
</ul>

<style>
  .top {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 4px 20px;
    padding-right: 14px;
  }
  .top label {
    display: flex;
    align-items: center;
    gap: 16px;
    min-height: var(--ctl);
    font-weight: 700;
    cursor: pointer;
  }
  .top p {
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  input {
    flex: none;
    width: 22px;
    height: 22px;
    margin: 0;
    accent-color: var(--accent);
    cursor: inherit;
  }
  ul {
    max-height: min(56dvh, calc(620px * var(--scale)));
    overflow-y: auto;
    overscroll-behavior: contain;
    border-block: 1px solid var(--line);
    scrollbar-width: thin;
    scrollbar-color: var(--fill-3) transparent;
  }
  li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    content-visibility: auto;
    contain-intrinsic-size: auto 72px;
  }
  li label {
    display: grid;
    grid-template-columns: auto auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 16px;
    min-height: calc(56px * var(--scale));
    padding: 8px 14px 8px 0;
    cursor: pointer;
  }
  li label:not(:has(.pic)) {
    grid-template-columns: auto minmax(0, 1fr) auto;
  }
  li label:hover {
    background: var(--fill);
  }
  .off {
    cursor: default;
  }
  .off b,
  .off .pic {
    opacity: 0.5;
  }
  .pic {
    width: calc(92px * var(--scale));
    aspect-ratio: 16 / 9;
    border-radius: 8px;
    overflow: hidden;
    background: var(--fill);
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .tx {
    display: grid;
    gap: 2px;
  }
  b {
    font-weight: 700;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .err {
    color: var(--bad);
  }
  .end {
    display: flex;
    align-items: center;
    gap: 16px;
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  .end small {
    color: var(--good);
    white-space: nowrap;
  }
  @media (max-width: 759px) {
    li label,
    li label:not(:has(.pic)) {
      gap: 12px;
      padding-right: 8px;
    }
    .pic {
      width: 72px;
    }
    .end {
      display: grid;
      justify-items: end;
      gap: 0;
    }
  }
</style>
