<!--
  The main action of the song selection page, with the K logo as a button that bounces to the beat
  being heard. `disc` is the circle at the bottom right; otherwise it is a regular button.
-->
<script lang="ts">
  import { innerWidth } from 'svelte/reactivity/window';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import { beat } from '@/lib/ui/beat';
  import Logo from '@/lib/ui/Logo.svelte';
  import { motion } from '@/lib/ui/motion';
  import { startsNow } from '../remote/start';
  let {
    disc = false,
    disabled = false,
    later = false,
    label: own,
    onclick,
  }: {
    disc?: boolean;
    /** Instead of the default text */
    label?: string;
    disabled?: boolean;
    /** Must be downloaded first, so it will not start right away */
    later?: boolean;
    onclick: () => void;
  } = $props();
  const now = $derived(!later && startsNow(room.room, (innerWidth.current ?? 0) >= 760)),
    label = $derived(
      own ?? (disabled ? t('songs.not_ready') : now ? t('songs.sing') : t('songs.add')),
    );
  let el = $state<HTMLElement>();
  $effect(() => {
    const e = el;
    if (!e) return;
    let was = -1;
    const put = (k: number, age: number) => {
      if (k === was) return;
      was = k;
      e.style.setProperty('--k', k.toFixed(3));
      e.style.setProperty('--r', age.toFixed(3));
    };
    return beat.on((x) => {
      const k = x && motion() === 'full' ? x.pulse : 0;
      put(k, k ? 1 - k : 1);
    });
  });
</script>

<button type="button" bind:this={el} class={{ disc }} {disabled} {onclick}>
  {#if disc}<i aria-hidden="true"></i>{/if}<span class="k" aria-hidden="true">
    <Logo size={disc ? 50 : 20} />
  </span><b>{label}</b>
</button>

<style>
  button {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    min-height: var(--ctl);
    padding: 0 calc(22px * var(--scale));
    border-radius: 99px;
    background: var(--accent);
    color: var(--on-accent);
    font-weight: 700;
    white-space: nowrap;
    transition:
      background 0.18s,
      opacity 0.18s;
  }
  button:hover {
    background: color-mix(in srgb, var(--accent) 88%, #000);
  }
  button:disabled {
    opacity: 0.45;
    cursor: default;
  }
  button:focus-visible {
    border-radius: 99px;
    outline-offset: 4px;
    outline-width: 3px;
  }
  .k {
    display: grid;
    transform: scale(calc(1 + var(--k, 0) * 0.16));
  }
  .disc {
    flex-direction: column;
    gap: calc(9px * var(--scale));
    width: calc(136px * var(--scale));
    height: calc(136px * var(--scale));
    padding: calc(6px * var(--scale)) 0 0;
    border-radius: 50%;
    box-shadow: 0 10px 34px rgb(0 0 0 / 0.45);
  }
  .disc:focus-visible {
    border-radius: 50%;
  }
  .disc b {
    font-size: var(--t-sm);
    line-height: 1.2;
  }
  .disc .k {
    transform: scale(calc(1 + var(--k, 0) * 0.13));
  }
  .disc:active .k {
    transform: scale(0.94);
  }
  i {
    position: absolute;
    inset: 0;
    border-radius: 50%;
    border: 2px solid var(--accent);
    opacity: calc(var(--k, 0) * 0.75);
    transform: scale(calc(1 + var(--r, 1) * 0.17));
    pointer-events: none;
  }
  @media (max-height: 520px) {
    .disc {
      width: 92px;
      height: 92px;
      gap: 4px;
      padding: 0;
    }
    .disc .k {
      zoom: 0.58;
    }
    .disc b {
      font-size: 14px;
    }
  }
</style>
