<script lang="ts">
  import type { Rank } from '@/lib/api/types';
  let { rank, size = 28 }: { rank: Rank; size?: number } = $props();
  const text = $derived(rank === 'sss_plus' ? 'SSS+' : rank.toUpperCase());
  const color = $derived(rank.startsWith('sss') ? '#ffe08a' : rank.startsWith('s') ? '#ffc48a' : rank.startsWith('a') ? '#a9d4ff' : '#c9c9d0');
</script>

<b style:font-size="{size}px" style:color>{text}</b>

<style>b { font-weight: 900; line-height: 1; letter-spacing: -.02em; }</style>
