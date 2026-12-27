<script lang="ts">
  import type { ScoreBreakdown } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { costliest, PARTS, WEIGHT } from './stats';
  /*
   * No radar chart: the six weights differ, the area changes with the order of the axes, and the
   * gap from recent results is not visible. Bars on a common baseline can be compared directly, and
   * the tick marks show the most recent songs.
   */
  let {
    avg,
    recent,
    n = 5,
  }: { avg: ScoreBreakdown; recent: ScoreBreakdown | null; n?: number } = $props();
  const diff = (k: (typeof PARTS)[number]) =>
    recent ? Math.round(recent[k]) - Math.round(avg[k]) : 0;
</script>

{#if recent}<p class="key">
    <span><i class="bar"></i>{t('profile.page.avg')}</span><span>
      <i class="tick"></i>{t('profile.page.last', { n })}
    </span>
  </p>{/if}
<table>
  <thead class="sr">
    <tr>
      <th></th><th></th><th>{t('profile.page.avg')}</th>{#if recent}<th>
          {t('profile.page.last', { n })}
        </th>{/if}
    </tr>
  </thead>
  <tbody>
    {#each PARTS as k (k)}<tr>
        <th scope="row">
          {t(`profile.part.${k}`)}<small>{t('profile.page.weight', { n: WEIGHT[k] })}</small>
        </th>
        <td class="plot" aria-hidden="true">
          <span class="track">
            <i class="bar" style:width="{avg[k]}%"></i>{#if recent}<i
                class="tick"
                style:left="{recent[k]}%"
              ></i>{/if}
          </span>
        </td><td class="num v">{Math.round(avg[k])}</td>
        {#if recent}<td class="num d">
            <span class="sr">{Math.round(recent[k])}</span><span aria-hidden="true">
              {diff(k) > 0 ? `+${diff(k)}` : diff(k) < 0 ? `−${-diff(k)}` : '±0'}
            </span>
          </td>{/if}
      </tr>{/each}
  </tbody>
</table>
<p class="note">{t('profile.page.gain', { name: t(`profile.part.${costliest(avg)}`) })}</p>

<style>
  .key {
    display: flex;
    gap: 20px;
    margin-bottom: 8px;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .key span {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .key i {
    position: static;
  }
  .key .bar {
    width: 18px;
  }
  .key .tick {
    transform: none;
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th,
  td {
    padding: 9px 0;
    text-align: left;
    font-weight: 700;
    vertical-align: middle;
  }
  th {
    width: calc(118px * var(--scale));
    white-space: nowrap;
  }
  small {
    font-size: var(--t-xs);
    font-weight: 500;
    color: var(--ink-2);
    margin-left: 8px;
  }
  .v {
    width: 44px;
    text-align: right;
  }
  .d {
    width: 48px;
    text-align: right;
    color: var(--ink-2);
    font-weight: 500;
  }
  .track {
    position: relative;
    display: block;
    height: 10px;
    border-radius: 0 4px 4px 0;
    background: var(--fill);
  }
  i {
    display: block;
  }
  .bar {
    height: 10px;
    border-radius: 0 4px 4px 0;
    background: var(--me);
  }
  .tick {
    position: absolute;
    top: -4px;
    width: 3px;
    height: 18px;
    border-radius: 2px;
    background: var(--ink);
    box-shadow: 0 0 0 2px var(--bg);
    transform: translateX(-50%);
  }
  .note {
    margin-top: 12px;
    color: var(--ink-2);
  }
</style>
