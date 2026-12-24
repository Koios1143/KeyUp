<!-- 評級徽章。S 以上與 A 是實心，B 以下是空心，不靠顏色也分得出高低。 -->
<script lang="ts">
  import type { Rank } from '@/lib/api/types';
  let { rank, size }: { rank: Rank; /** 高度 px */ size: number } = $props();
  const text = $derived(rank === 'sss_plus' ? 'SSS' : rank.toUpperCase()), plus = $derived(rank === 'sss_plus'), solid = $derived(/^[sa]/.test(rank)), color = $derived(rank.startsWith('sss') ? '#ffe08a' : rank.startsWith('s') ? '#ffc48a' : rank.startsWith('a') ? '#a9d4ff' : '#d4d4da');
</script>

<svg viewBox="0 0 60 48" height={size} width={size * 1.25} role="img" aria-label={text + (plus ? '+' : '')}>
  <path d="M14 2.5h32L57.5 24 46 45.5H14L2.5 24z" fill={solid ? color : 'rgb(12 12 15 / .86)'} stroke={solid ? 'rgb(12 12 15 / .5)' : color} stroke-width={solid ? 1.5 : 3} stroke-linejoin="round" />
  <text x={plus ? 27 : 30} y={text.length > 2 ? 30.6 : 32} text-anchor="middle" font-size={[27, 24, 19][text.length - 1]} fill={solid ? '#0b0b0d' : '#fff'}>{text}</text>{#if plus}<path d="M49 17.5v8M45 21.5h8" stroke="#0b0b0d" stroke-width="3" />{/if}
</svg>

<style>svg { display: block; flex: none; } text { font-weight: 900; letter-spacing: -.04em; }</style>
