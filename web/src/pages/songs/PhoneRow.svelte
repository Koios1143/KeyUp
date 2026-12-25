<!-- 手機清單的一列。右邊只有難度數字與加入。 -->
<script lang="ts">
  import { Check } from '@lucide/svelte';
  import type { Song } from '@/lib/api';
  import SongLine from '@/lib/songs/SongLine.svelte';
  import { t } from '@/lib/i18n';
  import { lib } from './library.svelte';
  import { hitOf, online, siteName } from './online.svelte';
  let { song: s, onclick }: { song: Song; onclick: () => void } = $props();
  const yes = $derived(lib.picked.has(s.id)), web = $derived(hitOf(s)), job = $derived(web && online.job(web));
</script>

{#snippet over()}{#if lib.picking}<span class={['ck', { yes }]}>{#if yes}<Check size={16} strokeWidth={3} />{/if}</span>{/if}{/snippet}
<button aria-pressed={lib.picking ? yes : undefined} {onclick}>{#if web}<SongLine song={s} size={72} rank={null} level={false} wrap length={!!s.duration_ms} note={job ? t(job.temporary ? 'songs.web.getting' : 'songs.web.adding', { n: Math.round(job.progress * 100) }) : [web.song_id ? t('import.in_library') : siteName(web.platform), s.artist].filter(Boolean).join(t('common.sep.comma'))} />{:else}<SongLine song={s} size={72} {over} />{/if}</button>

<style>
  button { flex: 1; min-width: 0; display: flex; padding: 7px 0; user-select: none; -webkit-user-select: none; -webkit-touch-callout: none; }
  .ck { position: absolute; left: 6px; top: 6px; display: grid; place-items: center; width: 28px; height: 28px; border-radius: 50%; border: 2px solid #fff; background: rgb(7 7 9 / .7); } .ck.yes { background: var(--accent); border-color: var(--accent); color: var(--on-accent); }
</style>
