<script lang="ts">
  import { MicOff } from '@lucide/svelte';
  import type { Part } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import RecordDot from '@/lib/ui/RecordDot.svelte';
  import type { Stage } from '../stage.svelte';
  /** 目前演唱者與即時分數。輪到誰，誰的名字比較亮。 */
  let { stage, now, align }: { stage: Stage; now: Part | null; align: 'left' | 'center' | 'right' } = $props();
  /** 共用一路收音時只有一個分數，名字寫在一起。 */
  const joined = $derived(stage.joined), list = $derived(joined ? stage.singers.slice(0, 1) : stage.singers), taped = (s: Stage['singers'][number]) => s.source !== 'none' && !!s.profile && stage.taping.has(s.profile.id), on = (p: Part) => list.length < 2 || now === null || now === 'all' || p === 'all' || p === now;
</script>

<ul class={align} style:--n={Math.max(1, list.length)}>
  {#each list as s (s.part)}{const score = $derived(stage.live[s.part])}
    <li class={{ off: !on(s.scorePart) }} style:color="var(--{list.length < 2 ? 'a' : s.part})">
      <span class="name">{#if joined ? stage.singers.some(taped) : taped(s)}<RecordDot />{/if}<span class="cut">{joined ? stage.singers.map((x) => stage.name(x)).join(t('stage.ready.and')) : stage.name(s)}{#if s.source === 'none' && !score && stage.scored && stage.role !== 'mirror' && stage.role !== 'native' && room.room?.phase === 'singing'}<MicOff size="1em" aria-label={t('stage.ready.mic_none')} />{/if}</span></span>
      {#if score}<b class="num">{score.total.toFixed(1)}</b>{/if}
    </li>
  {/each}
</ul>

<style>
  ul { height: 100%; display: flex; gap: clamp(14px, 3cqw, 56px); text-shadow: 0 1px 8px rgb(0 0 0 / .6); } .right { justify-content: flex-end; text-align: right; } .center { justify-content: center; text-align: center; }
  li { display: grid; align-content: start; max-width: calc((100cqw - (var(--n) - 1) * 14px) / var(--n)); transition: opacity .25s; } .off { opacity: .5; }
  .right .name { justify-content: flex-end; } .center .name { justify-content: center; }
  .name { display: flex; align-items: center; gap: .4em; font-weight: 700; font-size: max(14px, 25cqh); line-height: 1.35; } .name :global(svg) { display: inline-block; vertical-align: -.12em; margin-left: .35em; } b { font-weight: 500; font-size: max(20px, 50cqh); line-height: 1.12; }
</style>
