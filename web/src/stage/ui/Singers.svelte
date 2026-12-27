<script lang="ts">
  import { MicOff } from '@lucide/svelte';
  import type { Part } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import { standing } from './rank';
  import RecordDot from '@/lib/ui/RecordDot.svelte';
  import type { Stage } from '../stage.svelte';
  /** Current singers and live scores. The name of whoever has the turn is brighter. */
  let {
    stage,
    now,
    align,
    place = false,
  }: {
    /** When there is no room for the ranking, the place is written below the score */
    place?: boolean;
    stage: Stage;
    now: Part | null;
    align: 'left' | 'center' | 'right';
  } = $props();
  /** With a shared capture there is only one score, and the names are written together. */
  const joined = $derived(stage.joined),
    own = $derived(
      stage.together ? stage.singers.find((s) => s.memberId === room.memberId) : undefined,
    ),
    list = $derived(own ? [own] : joined ? stage.singers.slice(0, 1) : stage.singers),
    taped = (s: Stage['singers'][number]) =>
      s.source !== 'none' && !!s.profile && stage.taping.has(s.profile.id),
    on = (p: Part) => list.length < 2 || now === null || now === 'all' || p === 'all' || p === now;
</script>

<ul class={align} style:--n={Math.max(1, list.length)}>
  {#each list as s (s.part)}{const score = $derived(stage.live[s.part])}
    <li
      class={{ off: !on(s.scorePart) }}
      style:color="var(--{list.length < 2 && !own ? 'a' : s.part})"
    >
      {#if !(place && own && score)}<span class="name">
          {#if joined ? stage.singers.some(taped) : taped(s)}<RecordDot />{/if}<span class="cut">
            {joined
              ? stage.singers.map((x) => stage.name(x)).join(t('stage.ready.and'))
              : own
                ? t('together.you')
                : stage.name(
                    s,
                  )}{#if s.source === 'none' && !score && stage.scored && stage.role !== 'mirror' && stage.role !== 'native' && room.room?.phase === 'singing'}<MicOff
                size="1em"
                aria-label={t('stage.ready.mic_none')}
              />{/if}
          </span>
        </span>{/if}
      {#if score}<b class="num" data-skin="score">{score.total.toFixed(1)}</b>{/if}
      {#if place && own}{const w = $derived(
          standing(
            stage.live,
            stage.singers.map((x) => x.part),
            own.part,
          ),
        )}{#if w}<small class="num">
            {#if taped(own)}<RecordDot />{' '}{/if}{t(
              w.rank > 1
                ? 'together.rank_gap'
                : w.gap
                  ? 'together.rank_lead'
                  : 'together.rank_first',
              { n: w.rank, d: w.gap.toFixed(1) },
            )}
          </small>{/if}{/if}
    </li>
  {/each}
</ul>

<style>
  ul {
    height: 100%;
    display: flex;
    gap: clamp(14px, 3cqw, 56px);
    text-shadow: 0 1px 8px rgb(0 0 0 / 0.6);
  }
  .right {
    justify-content: flex-end;
    text-align: right;
  }
  .center {
    justify-content: center;
    text-align: center;
  }
  li {
    display: grid;
    align-content: start;
    max-width: calc((100cqw - (var(--n) - 1) * 14px) / var(--n));
    transition: opacity 0.25s;
  }
  .off {
    opacity: 0.5;
  }
  small {
    font-size: 14px;
    font-weight: 700;
    color: #fff;
    white-space: nowrap;
  }
  .right .name {
    justify-content: flex-end;
  }
  .center .name {
    justify-content: center;
  }
  .name {
    display: flex;
    align-items: center;
    gap: 0.4em;
    font-weight: 700;
    font-size: max(14px, 25cqh);
    line-height: 1.35;
  }
  .name :global(svg) {
    display: inline-block;
    vertical-align: -0.12em;
    margin-left: 0.35em;
  }
  b {
    font-weight: 500;
    font-size: max(20px, 50cqh);
    line-height: 1.12;
  }
</style>
