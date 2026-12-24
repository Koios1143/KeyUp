<script lang="ts">
  import { ChevronDown, Download, Plus } from '@lucide/svelte';
  import { onMount } from 'svelte';
  import { go, router } from '@/app/router.svelte';
  import { fileUrl, type Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { suggestKey } from '@/lib/state/keyfit';
  import { Governor } from '@/stage/render/quality';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { beat } from '@/lib/ui/beat';
  import Button from '@/lib/ui/Button.svelte';
  import Empty from '@/lib/ui/Empty.svelte';
  import Getting from '@/lib/ui/Getting.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import { carry } from '@/lib/ui/motion';
  import Action from './Action.svelte';
  import Backdrop from './Backdrop.svelte';
  import { beatsOf, mayInsert } from './extra';
  import Filters from './Filters.svelte';
  import { heads, nameOf } from './groups';
  import Info from './Info.svelte';
  import { lib } from './library.svelte';
  import { look } from './look';
  import PhoneRow from './PhoneRow.svelte';
  import { canImport } from '../import/allowed';
  import { reviews } from '../import/reviews.svelte';
  import { addSong } from '../remote/add';
  import { stageOn } from '../remote/start';
  import { previewer } from './preview.svelte';
  import Wheel from './Wheel.svelte';

  const today = Date.now(), titles = $derived(lib.q.trim() ? [] : heads(lib.items, lib.sort, today));
  let phone = $state(innerWidth < 760), input = $state<HTMLInputElement>(), key = $state(0), chorus = $state(false), roomy = $state(false), sheet = $state<Song | null>(null), dlg = $state<HTMLDialogElement>(), cover = $state<HTMLElement>(), back = $state<HTMLElement>(), title = $state<HTMLElement>(), hidden = $state(document.hidden), end = $state<HTMLElement>();
  const song = $derived(phone ? sheet : (lib.song ?? null)), isLink = $derived(/^https?:\/\//.test(lib.q.trim()));
  const online = $derived(`/import?q=${encodeURIComponent(lib.q.trim())}`);

  onMount(() => {
    const q = router.query.get('q'); if (q) lib.q = q; lib.load();
    const m = matchMedia('(max-width: 759px)'), f = () => (phone = m.matches); f(); m.addEventListener('change', f); return () => { m.removeEventListener('change', f); previewer.stop(); };
  });
  // 換歌時套用建議 Key、回到全曲，並在停留後試聽副歌。
  $effect(() => { void song?.id; chorus = false; });
  $effect(() => { const s = song; key = s && session.me?.singer.auto_key ? (suggestKey(s.range, lib.stats?.range) ?? 0) : 0; });
  /** 主機正在播放或即將開始時，這裡保持安靜。 */
  const busy = $derived(!!room.current && (!!room.transport?.playing || room.room?.phase === 'ready'));
  $effect(() => { if (song && lib.preview && !busy) previewer.play(song); else previewer.stop(); });
  $effect(() => { previewer.hush(hidden); });
  // 拍點跟著聽得到的聲音：試聽，或正在演唱的歌。
  const singing = $derived(room.current && room.transport?.playing && room.room?.phase === 'singing' ? room.current.song.id : null), heard = $derived(hidden ? null : (previewer.heard ?? singing)), own = $derived(!!previewer.heard);
  $effect(() => {
    const id = heard, time = own ? () => previewer.time() : () => room.position(); if (!id) { beat.set(null); return; }
    let on = true; beat.set({ id, time, beats: null }); void beatsOf(id).then((beats) => { if (on) beat.set({ id, time, beats }); }); return () => { on = false; beat.set(null); };
  });
  // 畫面跟不上時，背景先停止跟拍與移動。
  const governor = new Governor(); let slow = $state(0);
  $effect(() => { let last = 0; return beat.on((x) => { const now = performance.now(); if (x && last && governor.frame(now - last)) slow = governor.level; last = x ? now : 0; }); });
  // 右下角的按鈕蓋在播放列上，播放列的內容讓出位置。
  $effect(() => { if (phone || !song || lib.picking) return; const st = document.documentElement.style; st.setProperty('--k-room', 'calc(var(--gut) + 136px * var(--scale))'); return () => { st.removeProperty('--k-room'); }; });
  // 會在這台裝置開舞台時，趁試聽先載入舞台的程式。
  $effect(() => { if (phone || !song || stageOn(room.room)) return; const id = setTimeout(() => void import('@/pages/stage/Page.svelte').catch(() => {}), 1200); return () => clearTimeout(id); });
  // 手機清單捲到底時載入更多。
  $effect(() => { const e = end; if (!e) return; void lib.items.length; const o = new IntersectionObserver((x) => { if (x[0].isIntersecting) void lib.more(); }, { rootMargin: '900px' }); o.observe(e); return () => o.disconnect(); });
  $effect(() => { if (sheet && !dlg?.open) dlg?.showModal(); else if (!sheet) dlg?.close(); });

  function add(s: Song, next = false) {
    if (!s.readiness.playable) return; addSong(s, { next: next && mayInsert(), key, chorus }, () => carry({ 'song-cover': cover, 'song-title': title }, back, () => go('/stage'), 'kara:ready-shown', '.ready')); sheet = null;
  }
  function onkeydown(e: KeyboardEvent) {
    if (phone || document.querySelector('dialog[open]')) return; const el = e.target as HTMLElement, typing = el === input, field = typing || /^(INPUT|SELECT|TEXTAREA)$/.test(el.tagName), ctl = !typing && !!el.closest('button, a, select, [role=radio]');
    const step: Record<string, number> = { ArrowDown: 1, ArrowUp: -1, PageDown: 8, PageUp: -8 };
    if (e.key in step && (!field || typing)) { e.preventDefault(); lib.move(step[e.key]); }
    else if (e.key === 'Enter' && !ctl && !e.isComposing && lib.song) { e.preventDefault(); if (lib.picking) lib.toggle(lib.song); else add(lib.song, e.shiftKey); }
    else if (e.key === ' ' && lib.picking && !field && !ctl && lib.song) { e.preventDefault(); lib.toggle(lib.song); }
    else if (e.key === 'Escape' && lib.picking) lib.endPick();
    else if (e.key === 'Escape' && lib.q) { lib.q = ''; lib.load(); }
    else if (e.key === 'F2') { e.preventDefault(); lib.random(); }
    else if ((e.key === 'ArrowLeft' || e.key === 'ArrowRight') && !field) { e.preventDefault(); key = Math.max(-6, Math.min(6, key + (e.key === 'ArrowRight' ? 1 : -1))); }
    else if (e.key === '/' && !field) { e.preventDefault(); input?.focus(); }
    else if (!field && !e.ctrlKey && !e.metaKey && !e.altKey && (e.key === 'Process' || (e.key.length === 1 && e.key !== ' '))) input?.focus();
  }
</script>

<svelte:head><title>{t('common.songs')}</title></svelte:head>
<svelte:window {onkeydown} />
<svelte:document onvisibilitychange={() => (hidden = document.hidden)} />

{#snippet empty()}
  {#if lib.failed}<Empty title={t('songs.load_failed')} hint={t(`error.${lib.failed}`)}>{#if lib.failed === 'unauthorized'}<Button variant="primary" href="/login">{t('common.sign_in')}</Button>{:else}<Button onclick={() => lib.load()}>{t('common.retry')}</Button>{/if}</Empty>
  {:else if lib.q && !canImport()}<Empty title={t('songs.no_match', { q: lib.q.trim() })}><Button onclick={() => { lib.q = ''; lib.load(); }}>{t('songs.clear')}</Button></Empty>
  {:else if lib.q}<Empty title={isLink ? t('songs.import_link') : t('songs.no_match', { q: lib.q.trim() })}><Button variant="primary" href={online}>{isLink ? t('songs.import_now') : t('songs.search_online')}</Button></Empty>
  {:else if lib.filter === 'all' && !lib.lang && !canImport()}<Empty title={t('songs.empty')}>{#if !session.me}<Button variant="primary" href="/login">{t('common.sign_in')}</Button>{/if}</Empty>
  {:else if lib.filter === 'all' && !lib.lang}<Empty title={t('songs.empty')} hint={t('songs.empty_hint')}><div class="first"><Button variant="primary" href="/import">{t('songs.first')}</Button><Getting /></div></Empty>
  {:else}<Empty title={t('common.songs_count', { n: 0 })}><Button onclick={() => { lib.filter = 'all'; lib.lang = ''; lib.load(); }}>{t('songs.filter.all')}</Button></Empty>{/if}
{/snippet}

{#if phone}
  <main class={['phone', look]}>
    <header class="head"><h1>{t('common.songs')}</h1>{#if canImport()}<Button variant="ghost" href="/import"><Download size={20} />{t('common.import')}{#if reviews.mine.length}<span class="num" aria-label={t('import.review.count', { n: reviews.mine.length })}>{reviews.mine.length}</span>{/if}</Button>{/if}</header>
    <div class="stick"><Filters bind:input /></div>
    {#if lib.items.length}
      <ul>
        {#each lib.items as s, i (s.id)}
          {#if titles[i]}<li class="grp">{nameOf(titles[i]!)}</li>{/if}
          <li><PhoneRow song={s} onclick={() => { if (lib.picking) lib.toggle(s); else sheet = s; }} />
            {#if !lib.picking}<span class="plus"><IconButton label="{t('songs.add')}：{s.title}" disabled={!s.readiness.playable} onclick={() => room.enqueue(s)}><Plus /></IconButton></span>{/if}</li>
        {/each}
      </ul>
      <span bind:this={end}></span>
      {#if lib.q && canImport()}<Button href={online} wide>{t('songs.search_online')}</Button>{/if}
    {:else if !lib.loading}{@render empty()}{/if}
  </main>
  <dialog bind:this={dlg} class="full" aria-label={sheet?.title} onclose={() => (sheet = null)}>
    {#if sheet}<div class="bg" style:background-image={sheet.cover ? `url("${fileUrl(sheet.id, sheet.cover.path)}")` : ''} style:background-color={sheet.color}></div>
      <div class="col"><header><IconButton label={t('common.close')} onclick={() => (sheet = null)}><ChevronDown size={28} /></IconButton></header><Info song={sheet} bind:key bind:chorus bind:title onadd={(n) => sheet && add(sheet, n)} /></div>{/if}
  </dialog>
{:else}
  <main class={['wide', look]}>
    <Backdrop bind:el={back} {song} dir={slow ? 0 : lib.dir} quiet={slow > 0} />
    <div class="shade"></div>
    {#if lib.items.length && song}
      <section class="info"><Info {song} bind:key bind:chorus bind:title brief={roomy} main={false} onadd={(n) => add(song, n)} /></section>
      <section class="list"><Wheel {song} bind:key bind:chorus bind:roomy bind:cover onconfirm={(s) => add(s)} /></section>
    {:else if !lib.loading}<div class="none">{@render empty()}</div>{/if}
    <div class="top"><Filters bind:input /></div>
    {#if lib.items.length}<p class="keys num"><span><kbd>↑</kbd><kbd>↓</kbd>{t('songs.keys.move')}</span><span><kbd>←</kbd><kbd>→</kbd>{t('common.key')}</span>{#if lib.picking}<span><kbd>Space</kbd>{t('songs.pick.toggle')}</span>{:else}<span><kbd>Enter</kbd>{t('songs.keys.add')}</span>{/if}{#if mayInsert() && !lib.picking}<span><kbd>Shift</kbd><kbd>Enter</kbd>{t('songs.keys.next')}</span>{/if}<span>{lib.index + 1} / {lib.total}</span></p>{/if}
  </main>
  {#if song && !lib.picking}<div class="main"><Action disc disabled={!song.readiness.playable} onclick={() => add(song)} /></div>{/if}
{/if}

<style>
  .wide { position: fixed; inset: 0 0 0; overflow: hidden; }
  .bg { position: absolute; background-size: cover; background-position: center; } .main { position: fixed; z-index: 21; right: calc(var(--gut) - 14px); bottom: 12px; } .first { display: grid; justify-items: center; gap: 20px; }
  .shade { position: absolute; inset: 0; background: linear-gradient(90deg, rgb(6 6 7 / .66), rgb(6 6 7 / .14) 44%, rgb(6 6 7 / .56) 72%), linear-gradient(0deg, rgb(6 6 7 / .9), rgb(6 6 7 / .5) 30%, transparent 58%); }
  .info { position: absolute; left: var(--gut); bottom: calc(var(--bar-h) + 56px); width: min(46vw, 760px); max-height: calc(100dvh - var(--nav-h) - var(--bar-h) - 72px); display: grid; align-content: end; }
  .list { --foot: calc(var(--bar-h) - 10px); } .b .shade::after { content: ''; position: absolute; inset: 0 0 0 52vw; background: linear-gradient(90deg, transparent, rgb(9 9 11 / .82) 56px); }
  .list { position: absolute; right: 0; top: 0; bottom: 0; width: 48vw; -webkit-mask: linear-gradient(transparent calc(var(--nav-h) + 100px * var(--scale)), #000 calc(var(--nav-h) + 150px * var(--scale)), #000 calc(100% - var(--foot) - 50px), transparent calc(100% - var(--foot))); mask: linear-gradient(transparent calc(var(--nav-h) + 100px * var(--scale)), #000 calc(var(--nav-h) + 150px * var(--scale)), #000 calc(100% - var(--foot) - 50px), transparent calc(100% - var(--foot))); }
  .top { position: absolute; right: var(--gut); top: calc(var(--nav-h) + 4px); width: calc(48vw - var(--gut) - 72px); } .none { position: absolute; inset: 0; display: grid; place-content: center; }
  .keys { position: absolute; left: var(--gut); bottom: calc(var(--bar-h) + 14px); display: flex; gap: 20px; font-size: var(--t-xs); color: var(--ink-2); } .keys span { display: flex; align-items: center; gap: 5px; } kbd { font: inherit; padding: 0 7px; border: 1px solid var(--fill-3); border-radius: 5px; } @media (hover: none) { .keys { display: none; } }
  @media (max-width: 1700px) { .b .list { --foot: calc(20px + 136px * var(--scale)); } }
  @media (max-width: 1100px) { .top { width: calc(48vw - var(--gut)); } .a .list { --foot: calc(20px + 136px * var(--scale)); } }
  /* 手機橫放：搜尋與篩選排成一列，選中的歌不會被蓋住 */
  @media (min-width: 760px) and (max-height: 520px) {
    .info { bottom: calc(var(--bar-h) + 12px); max-height: calc(100dvh - var(--nav-h) - var(--bar-h) - 72px); } .top { left: var(--gut); width: auto; } .keys { display: none; }
    .a .list, .b .list { --foot: var(--bar-h); } .list { -webkit-mask: linear-gradient(transparent calc(var(--nav-h) + 52px), #000 calc(var(--nav-h) + 72px), #000 calc(100% - var(--foot) - 24px), transparent calc(100% - var(--foot))); mask: linear-gradient(transparent calc(var(--nav-h) + 52px), #000 calc(var(--nav-h) + 72px), #000 calc(100% - var(--foot) - 24px), transparent calc(100% - var(--foot))); }
  }
  .phone { padding: calc(18px + env(safe-area-inset-top)) var(--gut) calc(170px + env(safe-area-inset-bottom)); } .head { display: flex; align-items: center; justify-content: space-between; margin: -4px -12px 6px 0; } .stick { position: sticky; top: 0; z-index: 5; background: var(--bg); padding: 6px 0 8px; margin: 0 calc(var(--gut) * -1); padding-inline: var(--gut); }
  li { position: relative; display: flex; align-items: center; content-visibility: auto; contain-intrinsic-size: auto 84px; } .grp { padding: 18px 0 8px; font-weight: 700; contain-intrinsic-size: auto 50px; } .stick + ul .grp:first-child { padding-top: 8px; }
  .phone.a ul { margin: 0 calc(var(--gut) * -1); } .phone.a li + li:not(.grp) { margin-top: 5px; } .phone.a .grp { padding-left: var(--gut); } .a .plus { position: absolute; right: 8px; border-radius: 50%; background: rgb(12 12 15 / .72); }
  .full { width: 100vw; height: 100dvh; max-width: none; max-height: none; margin: 0; padding: 0; border: 0; background: var(--bg); color: inherit; overflow: hidden; } .full[open] { animation: up .32s var(--ease); } @keyframes up { from { transform: translateY(100%); } } .full .bg { inset: 0 0 42%; -webkit-mask: linear-gradient(#000 40%, transparent); mask: linear-gradient(#000 40%, transparent); }
  .col { position: relative; height: 100%; display: flex; flex-direction: column; justify-content: space-between; padding: calc(8px + env(safe-area-inset-top)) var(--gut) calc(28px + env(safe-area-inset-bottom)); overflow-y: auto; } .col header { justify-self: start; align-self: flex-start; margin-left: -8px; border-radius: 50%; background: rgb(12 12 15 / .6); }
</style>
