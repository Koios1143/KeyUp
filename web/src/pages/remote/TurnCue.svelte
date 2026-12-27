<!--
  Vibrate when your turn is coming up. Devices that cannot vibrate (iPhone) flash the screen edge
  instead.
-->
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
  /**
   * Alert once three seconds before the entry and again when the turn starts; the two vibrations
   * differ in length.
   */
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
    // At the moment singing starts, the time of the next entry changes to another one (or
    // disappears); section jumps do not count.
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
