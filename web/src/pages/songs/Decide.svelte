<!-- 決定要不要唱：自己的最佳成績、唱過幾次、這裡誰的分數最高。 -->
<script lang="ts">
  import type { Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import { mine } from '@/lib/songs/best.svelte';
  import Emblem from '@/lib/songs/Emblem.svelte';
  import { topOf, type Top } from './extra';
  let { song, size = 48 }: { song: Song; size?: number } = $props();
  let top = $state.raw<Top | null>(null);
  const best = $derived(mine.best.get(song.id)?.score), times = $derived(mine.sung.get(song.id) ?? 0), count = $derived(times ? t(mine.capped ? 'songs.sung_more' : 'songs.sung', { n: times }) : '');
  // 停留一下才查，快速捲動時不送請求。
  $effect(() => { const id = song.id; void mine.best; top = null; let on = true; const wait = setTimeout(async () => { const x = await topOf(id); if (on) top = x; }, 180); return () => { on = false; clearTimeout(wait); }; });
</script>

<div class="d">
  {#if best}<div class="x"><Emblem rank={best.rank} {size} /><p><b class="num">{best.total.toFixed(2)}</b><small>{t(top?.mine ? 'songs.best_here' : 'songs.best')}{#if count}<span class="num">{count}</span>{/if}</small></p></div>
  {:else}<p class="none">{t('songs.unsung_you')}</p>{/if}
  {#if top && !top.mine}<div class="x top"><Avatar profile={top.profile} size={size * 0.84} /><p><b class="num">{top.total.toFixed(2)}</b><small><span class="who cut">{top.profile?.name ?? t('songs.someone')}</span>{t('songs.top')}</small></p></div>{/if}
</div>

<style>
  .d { display: flex; flex-wrap: wrap; align-items: center; gap: 10px calc(28px * var(--scale)); min-height: calc(48px * var(--scale)); } .x { display: flex; align-items: center; gap: calc(12px * var(--scale)); animation: in .22s var(--ease); } @keyframes in { from { opacity: 0; } }
  b { display: block; font-size: calc(22px * var(--scale)); font-weight: 900; line-height: 1.15; } small { display: flex; gap: 10px; font-size: var(--t-xs); line-height: 1.35; color: var(--ink-2); white-space: nowrap; } .who { max-width: 9em; color: var(--ink); font-weight: 700; } .none { color: var(--ink-2); }
</style>
