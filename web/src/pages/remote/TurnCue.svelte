<!-- 快輪到自己時震動。不能震動的裝置（iPhone）改成畫面邊緣亮一下。 -->
<script lang="ts">
  import { myNext, type Turn } from '@/lib/relay';
  import type { Part } from '@/lib/api/types';
  import { tick } from './haptic';

  let {
    turns,
    ms,
    rate,
    mine,
    playing,
    color,
  }: { turns: Turn[]; ms: number; rate: number; mine: Part; playing: boolean; color: string } =
    $props();
  /** 開口前三秒提醒一次，輪到時再一次；兩次震動的長度不同。 */
  const AHEAD = 3000,
    can = 'vibrate' in navigator;
  let told = { at: -1, step: 0 },
    flash = $state(0);
  const next = $derived(myNext(turns, ms, mine));
  function cue(step: number) {
    if (can) tick(step === 1 ? 60 : [90, 70, 90]);
    else flash++;
  }
  let was: number | null = null;
  $effect(() => {
    const at = next,
      now = ms;
    if (!playing) {
      was = at;
      return;
    }
    if (at !== null && at - now <= AHEAD * rate && (told.at !== at || told.step < 1)) {
      told = { at, step: 1 };
      cue(1);
    }
    // 開始唱的那一刻，下一次開口的時間會變成別的（或沒有了）；跳段不算
    if (was !== null && at !== was && now >= was && now - was < 400 && told.step < 2) {
      told = { at: was, step: 2 };
      cue(2);
    }
    was = at;
  });
</script>

{#key flash}{#if flash}<div class="flash" style:--c={color} aria-hidden="true"></div>{/if}{/key}

<style>
  .flash {
    position: fixed;
    inset: 0;
    z-index: 50;
    pointer-events: none;
    box-shadow:
      inset 0 0 0 10px var(--c),
      inset 0 0 60px var(--c);
    opacity: 0;
    animation: flash 0.9s ease-out;
  }
  @keyframes flash {
    0% {
      opacity: 0;
    }
    15% {
      opacity: 0.9;
    }
    100% {
      opacity: 0;
    }
  }
</style>
