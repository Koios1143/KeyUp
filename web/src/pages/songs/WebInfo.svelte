<!-- 網路上的歌的資訊。還沒處理過，沒有難度、音域與試聽，只有影片本身的資料。 -->
<script lang="ts">
  import { ExternalLink, ListPlus } from '@lucide/svelte';
  import type { SearchHit } from '@/lib/api';
  import { lang, t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { clock } from '@/lib/ui/format';
  import { canKeep } from '../import/allowed';
  import Action from './Action.svelte';
  import { online, siteName } from './online.svelte';

  let { hit: h, onadd, main = true, title = $bindable() }: { hit: SearchHit; onadd: () => void; /** 這裡放主要動作；桌機的在右下角 */ main?: boolean; title?: HTMLElement } = $props();
  const job = $derived(online.job(h)), long = $derived(online.why(h)), stays = $derived(!!h.song_id || room.room?.party?.keep_requests);
  const facts = $derived([siteName(h.platform), h.duration_ms ? clock(h.duration_ms) : '', h.views ? t('import.views', { n: new Intl.NumberFormat(lang(), { notation: 'compact' }).format(h.views) }) : ''].filter(Boolean));
</script>

<article>
  <h1 bind:this={title}>{h.title}</h1>
  <p class="by">{h.uploader}</p>
  <p class="facts num">{#each facts as f (f)}<span>{f}</span>{/each}</p>
  {#if long}<p class="note warn">{long}</p>
  {:else if job}<p class="note num" role="status">{t(job.temporary ? 'songs.web.getting' : 'songs.web.adding', { n: Math.round(job.progress * 100) })}<i style:--p={job.progress}></i></p>
  {:else if h.song_id}<p class="note">{t('import.in_library')}</p>
  {:else}<p class="note">{t(stays ? 'songs.web.note_keep' : 'songs.web.note')}</p>{/if}
  <div class="act">
    {#if main}<Action later disabled={!!job || !!long} label={t('songs.add')} onclick={onadd} />{/if}
    {#if canKeep() && !h.song_id}<Button disabled={!!job || !!long} onclick={() => online.keep(h)}><ListPlus size={20} />{t('songs.web.keep')}</Button>{/if}
    <Button variant="ghost" href={h.url}><ExternalLink size={20} />{t('songs.web.open', { p: siteName(h.platform) })}</Button>
  </div>
</article>

<style>
  article { max-width: calc(620px * var(--scale)); text-shadow: 0 1px 18px rgb(0 0 0 / .5); }
  h1 { font-size: clamp(26px, calc(3.2vw * var(--scale)), calc(50px * var(--scale))); line-height: 1.16; letter-spacing: -.02em; display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; padding-bottom: .06em; overflow-wrap: anywhere; }
  .by { font-size: calc(22px * var(--scale)); font-weight: 700; margin-top: 10px; } .facts { display: flex; flex-wrap: wrap; gap: 4px 20px; margin-top: 12px; color: var(--ink-2); }
  .note { position: relative; max-width: 34em; margin-top: 18px; padding-bottom: 8px; } .warn { color: var(--warn); } i { position: absolute; left: 0; right: 0; bottom: 0; max-width: 320px; height: 3px; border-radius: 2px; background: linear-gradient(90deg, var(--ink) calc(var(--p) * 100%), var(--fill-3) 0); }
  .act { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; margin-top: 16px; }
  @media (min-width: 760px) and (max-height: 520px) { .facts { display: none; } h1 { font-size: 24px; -webkit-line-clamp: 1; line-clamp: 1; } .by { font-size: var(--t); margin-top: 2px; } .note, .act { margin-top: 8px; } }
</style>
