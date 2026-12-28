<script lang="ts">
  import { lang, t } from '@/lib/i18n';
  import { niceMax, weekStarts } from './stats';
  let { weekly }: { weekly: number[] } = $props();
  const max = $derived(niceMax(Math.max(...weekly))),
    dates = $derived(weekStarts(new Date(), weekly.length)),
    total = $derived(weekly.reduce((a, b) => a + b, 0)),
    peak = $derived(weekly.lastIndexOf(Math.max(...weekly)));
  const md = (d: Date) => d.toLocaleDateString(lang(), { month: 'numeric', day: 'numeric' }),
    week = (i: number) =>
      i === weekly.length - 1
        ? t('profile.page.week_this')
        : t('profile.page.week_of', { d: md(dates[i]) });
  let hot = $state<number | null>(null),
    plot = $state<HTMLElement>();
  const last = $derived(weekly.length - 1),
    at = $derived(hot ?? last),
    clampTo = (i: number) => Math.min(last, Math.max(0, i));
  /**
   * The whole chart is one control: touching or hovering anywhere shows that week, with no need to
   * hit a thin bar precisely.
   */
  function point(e: PointerEvent) {
    const q = plot!.getBoundingClientRect();
    hot = clampTo(Math.floor(((e.clientX - q.left) / q.width) * weekly.length));
  }
  function onkeydown(e: KeyboardEvent) {
    const to = (
      {
        ArrowLeft: at - 1,
        ArrowDown: at - 1,
        ArrowRight: at + 1,
        ArrowUp: at + 1,
        Home: 0,
        End: last,
      } as Record<string, number>
    )[e.key];
    if (to === undefined) return;
    e.preventDefault();
    hot = clampTo(to);
  }
</script>

<figure>
  <figcaption>{t('profile.page.week_total', { n: total })}</figcaption>
  <div
    class="plot"
    bind:this={plot}
    role="slider"
    tabindex="0"
    aria-label={t('profile.page.weekly')}
    aria-valuemin={1}
    aria-valuemax={weekly.length}
    aria-valuenow={at + 1}
    aria-valuetext="{week(at)}{t('common.sep.colon')}{t('common.songs_count', { n: weekly[at] })}"
    onpointerdown={point}
    onpointermove={point}
    onpointerleave={(e) => {
      if (e.pointerType === 'mouse') hot = null;
    }}
    onfocus={() => (hot ??= last)}
    onblur={() => (hot = null)}
    {onkeydown}
  >
    {#each [max, max / 2] as g (g)}<span class="grid num" style:bottom="{(g / max) * 100}%">
        <em>{g}</em>
      </span>{/each}
    {#each weekly as n, i (i)}<span class={['col', { hot: hot === i }]}>
        <i style:height="{(n / max) * 100}%">
          {#if hot === null && n > 0 && (i === peak || i === weekly.length - 1)}<b class="num">
              {n}
            </b>{/if}
        </i>
      </span>{/each}
    {#if hot !== null}<div
        class="tip"
        style:left="{((hot + 0.5) / weekly.length) * 100}%"
        style:bottom="calc({(weekly[hot] / max) * 100}% + 10px)"
      >
        <b class="num">{t('common.songs_count', { n: weekly[hot] })}</b>{week(hot)}
      </div>{/if}
  </div>
  <div class="x num" aria-hidden="true">
    {#each dates as d, i (i)}<span>
        {(weekly.length - 1 - i) % 3 === 2
          ? md(d)
          : i === weekly.length - 1
            ? t('profile.page.week_this')
            : ''}
      </span>{/each}
  </div>
</figure>

<style>
  figcaption {
    color: var(--ink-2);
    margin-bottom: 28px;
  }
  .plot {
    position: relative;
    display: flex;
    touch-action: pan-y;
    cursor: default;
    height: calc(150px * var(--scale));
    margin-left: 28px;
    border-bottom: 1px solid var(--fill-3);
  }
  .grid {
    position: absolute;
    inset-inline: 0;
    height: 1px;
    background: var(--line);
    pointer-events: none;
  }
  em {
    position: absolute;
    right: calc(100% + 8px);
    transform: translateY(-50%);
    font-style: normal;
    font-size: var(--t-xs);
    color: var(--ink-3);
  }
  .col {
    flex: 1;
    display: grid;
    justify-items: center;
    align-items: end;
    height: 100%;
  }
  i {
    position: relative;
    width: min(24px, 62%);
    min-height: 1px;
    border-radius: 4px 4px 0 0;
    background: var(--me);
    transition: opacity 0.15s;
  }
  .plot:has(.hot) .col:not(.hot) i {
    opacity: 0.5;
  }
  i b {
    position: absolute;
    inset: auto -10px 100%;
    text-align: center;
    font-style: normal;
    margin-bottom: 3px;
  }
  .tip {
    position: absolute;
    z-index: 2;
    transform: translateX(-50%);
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
    margin: 8px 0 0 28px;
    font-size: var(--t-xs);
    color: var(--ink-3);
  }
  .x span {
    flex: 1;
    text-align: center;
    white-space: nowrap;
    display: grid;
    justify-content: center;
    width: 0;
    overflow: visible;
  }
  .x span:last-child {
    justify-content: end;
  }
</style>
