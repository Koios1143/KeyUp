<script lang="ts">
  import { go } from '@/app/router.svelte';
  import type { Performance } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { ago, keyText } from '@/lib/ui/format';
  import { PARTS } from '../profile/stats';
  import { signed } from './view';
  /**
   * Line chart of past total scores. Each point is one performance, the large solid point is the
   * current one; points can be clicked to open them.
   */
  let { list, now }: { list: Performance[]; now: string } = $props();
  const shown = $derived(list.slice(-24)),
    skip = $derived(list.length - shown.length),
    at = $derived(list.findIndex((p) => p.id === now)),
    cur = $derived(list[at]),
    prev = $derived(at > 0 ? list[at - 1] : null),
    best = $derived(list.reduce((a, b) => (b.score!.total > a.score!.total ? b : a)));
  const lo = $derived(
      Math.max(0, Math.floor((Math.min(...shown.map((p) => p.score!.total)) - 4) / 10) * 10),
    ),
    H = 190,
    x = (i: number) => (shown.length === 1 ? 50 : 3 + (i / (shown.length - 1)) * 94),
    y = (v: number) => 8 + (1 - (v - lo) / (100 - lo)) * (H - 16);
  const ticks = $derived(Array.from({ length: 3 }, (_, i) => lo + ((100 - lo) / 2) * i));
  let hot = $state<number | null>(null);
  const cols = $derived([
    { k: 'now', p: cur },
    ...(prev ? [{ k: 'before', p: prev }] : []),
    ...(best.id !== now && best.id !== prev?.id ? [{ k: 'best_col', p: best }] : []),
  ] as { k: 'now' | 'before' | 'best_col'; p: Performance }[]);
</script>

<div class="two">
  <figure>
    <div
      class="plot"
      style:height="{H}px"
      role="group"
      aria-label={t('profile.result.chart_label')}
      onpointerleave={() => (hot = null)}
    >
      {#each ticks as v (v)}<span class="grid num" style:top="{y(v)}px"><em>{v}</em></span>{/each}
      <svg viewBox="0 0 100 {H}" preserveAspectRatio="none" aria-hidden="true">
        <polyline
          points={shown.map((p, i) => `${x(i)},${y(p.score!.total)}`).join(' ')}
          vector-effect="non-scaling-stroke"
        />
      </svg>
      {#each shown as p, i (p.id)}<button
          type="button"
          class={{ now: p.id === now }}
          style:--gap="{94 / Math.max(1, shown.length - 1)}%"
          style:left="{x(i)}%"
          style:top="{y(p.score!.total)}px"
          aria-label="{t('profile.result.attempt', { n: skip + i + 1 })}{t(
            'common.sep.comma',
          )}{p.score!.total.toFixed(2)}{t('common.sep.comma')}{ago(p.sung_at)}"
          aria-current={p.id === now ? 'true' : undefined}
          onpointerenter={() => (hot = i)}
          onfocus={() => (hot = i)}
          onblur={() => (hot = null)}
          onclick={() => go(`/results/${p.id}`)}
        >
          <i></i>{#if p.id === now && (hot === null || hot === i)}<b class="num">
              {p.score!.total.toFixed(1)}
            </b>{/if}
        </button>{/each}
      {#if hot !== null && shown[hot] && shown[hot].id !== now}{const p = $derived(shown[hot])}
        <div
          class="tip"
          style:left="{Math.min(88, Math.max(12, x(hot)))}%"
          style:top="{y(p.score!.total) - 14}px"
        >
          <b class="num">{p.score!.total.toFixed(2)}</b>{ago(p.sung_at)}　{keyText(p.key)}
        </div>{/if}
    </div>
    <p class="x num">
      <span>{t('profile.result.attempt', { n: skip + 1 })}</span>{#if shown.length > 1}<span>
          {t('profile.result.attempt', { n: list.length })}
        </span>{/if}
    </p>
  </figure>
  <table class="num">
    <thead>
      <tr>
        <th></th>{#each cols as c (c.k)}<th scope="col">
            {t(`profile.result.${c.k}`)}
          </th>{/each}{#if prev}<th scope="col">{t('profile.result.change')}</th>{/if}
      </tr>
    </thead>
    <tbody>
      <tr class="sum">
        <th scope="row">{t('profile.result.total')}</th>{#each cols as c (c.k)}<td>
            {c.p.score!.total.toFixed(2)}
          </td>{/each}{#if prev}<td>{signed(cur.score!.total - prev.score!.total, 2)}</td>{/if}
      </tr>
      {#each PARTS as k (k)}<tr>
          <th scope="row">{t(`profile.part.${k}`)}</th>{#each cols as c (c.k)}<td>
              {Math.round(c.p.score!.breakdown[k])}
            </td>{/each}{#if prev}{const d = $derived(
              Math.round(cur.score!.breakdown[k]) - Math.round(prev.score!.breakdown[k]),
            )}<td class={{ up: d > 0, down: d < 0 }}>{signed(d, 0)}</td>{/if}
        </tr>{/each}
    </tbody>
  </table>
</div>

<style>
  .two {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 40px clamp(40px, 6vw, 96px);
    align-items: start;
  }
  .plot {
    position: relative;
    margin-left: 36px;
  }
  .grid {
    position: absolute;
    inset-inline: 0;
    height: 1px;
    background: var(--line);
  }
  em {
    position: absolute;
    right: calc(100% + 10px);
    transform: translateY(-50%);
    font-style: normal;
    font-size: var(--t-xs);
    color: var(--ink-3);
  }
  svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    overflow: visible;
  }
  polyline {
    fill: none;
    stroke: var(--me);
    stroke-width: 2;
    stroke-linejoin: round;
    stroke-linecap: round;
  }
  button {
    position: absolute;
    display: grid;
    place-items: center;
    width: clamp(24px, var(--gap), 44px);
    height: 44px;
    transform: translate(-50%, -50%);
  }
  i {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: var(--me);
    box-shadow: 0 0 0 2px var(--bg);
    transition: transform 0.18s var(--ease);
  }
  button:hover i {
    transform: scale(1.4);
  }
  .now i {
    width: 15px;
    height: 15px;
    background: var(--ink);
  }
  .now b {
    position: absolute;
    bottom: calc(50% + 12px);
    font-size: var(--t-lg);
    font-weight: 900;
  }
  .tip {
    position: absolute;
    z-index: 2;
    transform: translate(-50%, -100%);
    padding: 7px 12px;
    border-radius: 10px;
    background: #f3f3f5;
    color: #17171a;
    font-size: var(--t-xs);
    white-space: nowrap;
    pointer-events: none;
  }
  .tip b {
    display: block;
    font-size: var(--t);
  }
  .x {
    display: flex;
    justify-content: space-between;
    margin: 8px 0 0 36px;
    font-size: var(--t-xs);
    color: var(--ink-3);
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th,
  td {
    padding: 8px 0;
    text-align: right;
    font-weight: 500;
  }
  th:first-child {
    text-align: left;
    font-weight: 700;
  }
  thead th {
    font-size: var(--t-xs);
    color: var(--ink-2);
    padding-top: 0;
  }
  tbody tr {
    border-top: 1px solid var(--line);
  }
  .sum td {
    font-weight: 900;
  }
  .up {
    color: var(--good);
  }
  .down {
    color: var(--bad);
  }
  @media (max-width: 899px) {
    .two {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
