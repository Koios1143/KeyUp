<!--
  Singer card in a relay: who is singing now, who is next, how many seconds are left, and the team
  total score.
-->
<script lang="ts">
  import type { Part } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import RecordDot from '@/lib/ui/RecordDot.svelte';
  import ProfileCard from '@/lib/ui/ProfileCard.svelte';
  import type { Stage } from '../stage.svelte';

  let {
    stage,
    colors,
    align,
  }: { stage: Stage; colors: Record<Part, string>; align: 'left' | 'center' | 'right' } = $props();
  const turn = $derived(stage.turn),
    part = $derived(turn?.part ?? 'all'),
    who = $derived(turn?.now ?? []),
    one = $derived(part !== 'all' && who.length === 1 ? who[0] : null),
    score = $derived(one ? stage.live[one.scorePart] : undefined),
    taped = $derived(who.some((s) => s.profile && stage.taping.has(s.profile.id))),
    left = $derived(turn?.next ? Math.ceil(turn.left) : 0);
  const names = (l: Stage['singers'], p: Part | null) =>
    p === 'all' ? t('queue.cast.together') : l.map((s) => stage.name(s)).join(t('stage.ready.and'));
</script>

{#if turn}
  <div class={['plate', align]}>
    {#key part}<div class="who" style:--w="min(56cqw, 560cqh)">
        {#if one?.profile}<ProfileCard
            profile={one.profile}
            layout="compact"
            color={colors[part]}
          />
        {:else}<b class="all" style:color={colors[part]}>
            {#each who as s (s.part)}<span class="ava">
                <Avatar profile={s.profile} size={40} />
              </span>{/each}<span class="cut">{names(who, part)}</span>
          </b>{/if}
        {#if taped}<span class="tape"><RecordDot /></span>{/if}
      </div>{/key}
    <div class="side">
      {#if score || stage.team !== null}<p class="num">
          {#if score}<b style:color={colors[part]}>
              {score.total.toFixed(1)}
            </b>{/if}{#if stage.team !== null}<span>
              {t('stage.relay.team', { n: stage.team.toFixed(1) })}
            </span>{/if}
        </p>{/if}
      {#if turn.next}<p class={['next', { soon: left <= 3 }]}>
          <span class="cut">
            {t('stage.relay.next', { name: names(turn.next, turn.nextPart) })}
          </span><b class="num" style:color={colors[turn.nextPart ?? 'all']}>
            {t('stage.relay.in', { n: left })}
          </b>
        </p>{:else}<p class="next">{t('stage.relay.last')}</p>{/if}
    </div>
  </div>
{/if}

<style>
  .plate {
    height: 100%;
    display: flex;
    align-items: center;
    gap: clamp(12px, 2.4cqw, 40px);
    text-shadow: 0 1px 8px rgb(0 0 0 / 0.6);
  }
  .right {
    flex-direction: row-reverse;
    text-align: right;
  }
  .center {
    justify-content: center;
  }
  .tape {
    position: absolute;
    top: -0.3em;
    right: -0.3em;
    display: flex;
    font-size: max(16px, 32cqh);
  }
  .who {
    position: relative;
    flex: none;
    max-width: 58cqw;
    animation: turn 0.32s var(--ease);
  }
  .who > :global(.card) {
    --w: min(56cqw, 560cqh);
    text-shadow: none;
  }
  @keyframes turn {
    from {
      opacity: 0;
      translate: 0 12px;
    }
  }
  :global(.calm-motion) .who {
    animation-name: plain;
  }
  @keyframes plain {
    from {
      opacity: 0;
    }
  }
  .all {
    display: flex;
    align-items: center;
    font-weight: 900;
    font-size: max(18px, 40cqh);
  }
  .ava {
    display: flex;
  }
  .ava + .ava {
    margin-left: -14px;
  }
  .ava + .cut {
    margin-left: 0.5em;
  }
  .side {
    min-width: 0;
    flex: 0 1 auto;
  }
  p {
    display: flex;
    align-items: baseline;
    gap: 0.6em;
    font-size: max(14px, 25cqh);
    line-height: 1.35;
    font-weight: 700;
  }
  .right p {
    justify-content: flex-end;
  }
  p.num b {
    font-weight: 700;
    font-size: 1.45em;
    line-height: 1.1;
  }
  p.num span {
    color: var(--ink-2);
    white-space: nowrap;
  }
  .next {
    color: var(--ink-2);
    transition: color 0.2s;
  }
  .next b {
    flex: none;
    white-space: nowrap;
  }
  .soon {
    color: var(--ink);
  }
</style>
