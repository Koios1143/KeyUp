<!--
  Rank badge. S and above and A are filled, B and below are outlined, so high and low can be told
  apart without color.
-->
<script lang="ts">
  import type { Rank } from '@/lib/api/types';
  import { skin } from '@/lib/state/skin.svelte';
  import { rounded } from './plate';
  let { rank, size }: { rank: Rank; /** Height in px */ size: number } = $props();
  const text = $derived(rank === 'sss_plus' ? 'SSS' : rank.toUpperCase()),
    plus = $derived(rank === 'sss_plus'),
    solid = $derived(/^[sa]/.test(rank)),
    color = $derived(
      rank.startsWith('sss')
        ? '#ffe08a'
        : rank.startsWith('s')
          ? '#ffc48a'
          : rank.startsWith('a')
            ? '#a9d4ff'
            : '#d4d4da',
    );
  /** Use the skin's rank image when there is one; fall back to the badge if it cannot be read */
  const url = $derived(skin.look.draw.ranks[rank]);
  let bad = $state<string | null>(null);
  const d = $derived(
    rounded(
      [
        [14, 2.5],
        [46, 2.5],
        [57.5, 24],
        [46, 45.5],
        [14, 45.5],
        [2.5, 24],
      ],
      Math.min(9, skin.look.theme.radius_px * 0.55),
    ),
  );
</script>

{#if url && bad !== url}<img
    data-skin="emblem"
    src={url}
    height={size}
    style:max-width="{size * 1.7}px"
    alt={text + (plus ? '+' : '')}
    draggable="false"
    onerror={() => (bad = url)}
  />{:else}<svg
    data-skin="emblem"
    viewBox="0 0 60 48"
    height={size}
    width={size * 1.25}
    role="img"
    aria-label={text + (plus ? '+' : '')}
  >
    <path
      {d}
      fill={solid ? color : 'rgb(12 12 15 / .86)'}
      stroke={solid ? 'rgb(12 12 15 / .5)' : color}
      stroke-width={solid ? 1.5 : 3}
    />
    <text
      x={plus ? 27 : 30}
      y={[33.6, 32.6, 31][text.length - 1]}
      text-anchor="middle"
      font-size={[27, 24, 19][text.length - 1]}
      fill={solid ? '#0b0b0d' : '#fff'}
    >
      {text}
    </text>{#if plus}<path d="M49 17.5v8M45 21.5h8" stroke="#0b0b0d" stroke-width="3" />{/if}
  </svg>{/if}

<style>
  svg,
  img {
    display: block;
    flex: none;
  }
  img {
    width: auto;
    object-fit: contain;
  }
  text {
    font-weight: 900;
    letter-spacing: -0.04em;
  }
</style>
