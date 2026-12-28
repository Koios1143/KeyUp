<script lang="ts">
  import type { Rank } from '@/lib/api/types';
  import { skin } from '@/lib/state/skin.svelte';
  let { rank, size = 28 }: { rank: Rank; size?: number } = $props();
  const text = $derived(rank === 'sss_plus' ? 'SSS+' : rank.toUpperCase()),
    url = $derived(skin.look.draw.ranks[rank]);
  const color = $derived(
    rank.startsWith('sss')
      ? '#ffe08a'
      : rank.startsWith('s')
        ? '#ffc48a'
        : rank.startsWith('a')
          ? '#a9d4ff'
          : '#c9c9d0',
  );
  /** Use the built-in letters when the image cannot be read. */
  let bad = $state<string | null>(null);
</script>

<!--
  The image height follows the letter height, and the excess above and below is taken back with
  negative margins, so the layout does not shift when an image is used
-->
<b data-skin="rank" data-rank={rank} style:font-size={size ? `${size}px` : null} style:color>
  {#if url && bad !== url}<img src={url} alt={text} onerror={() => (bad = url)} />{:else}{text}{/if}
</b>

<style>
  b {
    font-weight: 900;
    line-height: 1;
    letter-spacing: -0.02em;
  }
  img {
    display: inline-block;
    vertical-align: middle;
    height: 1.16em;
    margin: -0.08em 0;
    width: auto;
    max-width: 3.6em;
    object-fit: contain;
  }
</style>
