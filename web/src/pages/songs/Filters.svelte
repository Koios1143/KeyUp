<script lang="ts">
  import { Dices, Download, ListChecks, ListPlus, LoaderCircle, Search, X } from '@lucide/svelte';
  import type { Lang } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import AddToPlaylist from '@/lib/ui/AddToPlaylist.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Export from '../playlists/Export.svelte';
  import { lib, type Filter } from './library.svelte';
  import { online } from './online.svelte';
  let { input = $bindable() }: { input?: HTMLInputElement } = $props();
  let timer: ReturnType<typeof setTimeout>, adding = $state(false), exporting = $state(false);
  const chosen = $derived([...lib.picked.values()]), member = $derived(!!session.me && !session.isGuest);
  const filters: Filter[] = ['all', 'favorites', 'unsung', 'review'], langs: Lang[] = ['zh', 'yue', 'nan', 'ja', 'en', 'ko'], sorts = ['recent', 'added', 'title', 'artist', 'played', 'difficulty'] as const;
  const typed = () => { clearTimeout(timer); timer = setTimeout(() => lib.load(), 160); };
</script>

<div class="f">
  <label class="s"><Search size={22} /><input bind:this={input} bind:value={lib.q} type="search" enterkeyhint="search" autocomplete="off" spellcheck="false" placeholder={t(online.on ? 'songs.web.ph' : 'songs.search_ph')} aria-label={t('songs.search')} oninput={typed} />
    {#if online.waiting}<LoaderCircle class="spin" size={22} aria-hidden="true" />{/if}
    {#if lib.q}<IconButton label={t('songs.clear')} onclick={() => { lib.q = ''; lib.load(); input?.focus(); }}><X size={20} /></IconButton>{/if}</label>
  {#if lib.picking}<div class="r pick" role="toolbar" aria-label={t('songs.pick.start')}><b class="num" role="status">{chosen.length ? t('songs.pick.n', { n: chosen.length }) : t('songs.pick.none')}</b><Button disabled={!chosen.length} onclick={() => (adding = true)}><ListPlus size={20} />{t('songs.pick.add')}</Button><Button disabled={!chosen.length} onclick={() => (exporting = true)}><Download size={20} />{t('songs.pick.export')}</Button><IconButton label={t('songs.pick.end')} onclick={() => lib.endPick()}><X size={20} /></IconButton></div>
  {:else}<div class="r">
    <div class="chips" role="radiogroup" aria-label={t('songs.filter_label')}>{#each filters as f (f)}<button role="radio" aria-checked={lib.filter === f} onclick={() => { lib.filter = f; lib.load(); }}>{t(`songs.filter.${f}`)}</button>{/each}</div>
    <select aria-label={t('songs.lang')} bind:value={lib.lang} onchange={() => lib.load()}><option value="">{t('songs.all_langs')}</option>{#each langs as l (l)}<option value={l}>{t(`common.lang.${l}`)}</option>{/each}</select>
    <select aria-label={t('songs.sort.label')} bind:value={lib.sort} onchange={() => lib.load()}>{#each sorts as s (s)}<option value={s}>{t(`songs.sort.${s}`)}</option>{/each}</select>
    <!-- svelte-ignore a11y_no_static_element_interactions --><span class="dice" oncontextmenu={(e) => { e.preventDefault(); lib.unrandom(); }}><IconButton label={t('songs.random')} onclick={() => lib.random()}><Dices size={22} /></IconButton></span>
    {#if member && lib.items.length}<span class="many"><IconButton label={t('songs.pick.start')} onclick={() => (lib.picking = true)}><ListChecks size={22} /></IconButton></span>{/if}
  </div>{/if}
</div>
{#if member}<AddToPlaylist bind:open={adding} songs={chosen} ondone={() => lib.endPick()} /><Export bind:open={exporting} songs={chosen} ondone={() => lib.endPick()} />{/if}

<style>
  .f { display: grid; gap: 8px; } .s { display: flex; align-items: center; gap: 12px; height: calc(52px * var(--scale)); border-bottom: 2px solid rgb(255 255 255 / .34); transition: border-color .18s; } .s:focus-within { border-color: #fff; }
  input { flex: 1; border: 0; background: none; outline: 0; font-size: var(--t-lg); font-weight: 700; caret-color: var(--accent); appearance: none; } input::placeholder { color: var(--ink-2); } input::-webkit-search-cancel-button { display: none; }
  .r { display: flex; align-items: center; gap: 4px; flex-wrap: wrap; } .pick { gap: 8px; } .pick b { margin-right: auto; white-space: nowrap; } .many { flex: none; } .chips { display: flex; margin-right: auto; } .chips button { padding: 0 14px 0 0; height: var(--ctl); font-weight: 700; color: var(--ink-2); white-space: nowrap; } .chips button:hover { color: var(--ink); } .chips [aria-checked='true'] { color: var(--ink); text-decoration: underline; text-underline-offset: 8px; text-decoration-thickness: 2px; text-decoration-color: var(--accent); }
  select { appearance: none; field-sizing: content; background: none; border: 0; height: var(--ctl); padding: 0 10px; font-weight: 700; color: var(--ink-2); cursor: pointer; border-radius: 99px; } select:hover { color: var(--ink); background: var(--fill); }
  @media (max-width: 1100px) { .chips button { padding-right: 10px; } select { padding: 0 6px; } }
  @media (max-width: 1000px) { .dice { display: none; } }
  @media (max-width: 759px) { .pick :global(.b svg:not(:only-child)) { display: none; } .s { height: 48px; border: 0; background: var(--fill-2); border-radius: 12px; padding: 0 4px 0 14px; } input { font-size: 17px; } .r { flex-wrap: nowrap; overflow-x: auto; margin: 0 calc(var(--gut) * -1); padding: 0 var(--gut); scrollbar-width: none; } .chips { gap: 8px; margin-right: 4px; flex: none; } select { flex: none; } .chips button { height: 44px; padding: 0 16px; border-radius: 99px; background: var(--fill); color: var(--ink); } .chips [aria-checked='true'] { background: var(--accent); color: var(--on-accent); text-decoration: none; } .dice { display: none; } }
  @media (min-width: 760px) and (max-height: 520px) { .f { grid-template-columns: minmax(0, 1fr) auto; gap: 20px; } .s { height: 48px; } .r { flex-wrap: nowrap; } }
</style>
