<!-- 桌機清單的一列：左邊斜切的難度色塊與暗面，封面在右邊清楚露出。鍵盤操作由整個清單處理。 -->
<script lang="ts">
  import { Check, CloudDownload, Heart, ListMusic } from '@lucide/svelte';
  import { fileUrl, type Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { mine } from '@/lib/songs/best.svelte';
  import Emblem from '@/lib/songs/Emblem.svelte';
  import { difficulty, levelColor } from '@/lib/songs/level';
  import { strip } from '@/lib/songs/plate';
  import { prefs } from '@/lib/state/prefs.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { clock } from '@/lib/ui/format';
  import { statusOf } from '@/app/queue/spots';
  import { isNew } from './extra';
  import { lib } from './library.svelte';
  import { hitOf, online } from './online.svelte';

  export type Place = { x: number; y: number; h: number; /** 離選取多遠，0 到 1 */ far: number; /** 離中央多近，1 是正中央；大小跟著它連續變化，不會突然跳一下 */ near: number };
  let { song: s, on, open, narrow, place: p, rem, at, today, onclick, cover = $bindable() }: { song: Song; on: boolean; /** 選中的列展開 */ open: boolean; narrow: boolean; place: Place; rem: number; /** 待唱第幾首，0 是正在播放 */ at: number | undefined; today: number; onclick: () => void; cover?: HTMLElement } = $props();
  let box = $state<HTMLElement>(); const web = $derived(hitOf(s)), spot = $derived(web ? online.spot(web) : null), nth = $derived(web ? spot?.at : at), st = $derived(spot?.at ? statusOf(spot.item, online.jobFor(spot)) : null);
  const best = $derived(mine.best.get(s.id)?.score), diff = $derived(difficulty(s)), tone = $derived(levelColor(s.difficulty ?? 1)), yes = $derived(lib.picking && lib.picked.has(s.id)), big = $derived(p.near > 0.5);
  // 外框與焦點框用同一條線。寬度往右超出畫面。
  const h = $derived(Math.round(p.h * 10) / 10), slant = $derived(h * 0.2), radius = $derived(prefs.ui.theme.radius_px * rem), block = $derived((narrow ? 54 + 8 * p.near : 66 + 16 * p.near) * rem);
  const edge = $derived(strip(4000, h, slant, radius));
  $effect(() => { if (on && box) cover = box; });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<li id="opt-{s.id}" data-song={s.id} role="option" aria-selected={lib.picking ? yes : on} class={{ on: big, mid: p.near > 0, open, narrow, web }} style:height="{h}px" style:clip-path="path('{edge}')" style:--h="{h}px" style:--s="{slant}px" style:--l="{block}px" style:transform="translate3d({p.x}px, calc({p.y}px - 50%), 0)" style:--x="{p.x}px" style:--far={p.far} style:--n={Math.round(p.near * 200) / 200} {onclick}>
  <span class="art" bind:this={box}>{#if s.cover}<img src={fileUrl(s.id, s.cover.path)} alt="" decoding="async" draggable="false" referrerpolicy="no-referrer" />{:else}<i style:background={s.color ?? '#2a2a30'}></i>{/if}</span><span class="side"></span>
  {#if web}<span class="lv wait">{t('songs.web.tag')}</span>{:else if s.mode === 'simple'}<span class="lv plain" title={t('import.simple_hint')}>{t('import.simple_tag')}</span>{:else if !s.readiness.stems}<span class="lv wait">{t('songs.not_ready')}</span>{:else if diff}<span class="lv num" style:background={tone.bg} style:color={tone.ink} title={t('songs.difficulty')}><span class="sr">{t('songs.difficulty')} </span>{diff.text}</span>{:else}<span class="lv wait" title={t('songs.difficulty')}>–</span>{/if}
  <div class="txt"><b class="cut">{s.title}</b>
    <small class="num">{#if nth !== undefined}<span class="m strong"><ListMusic size={15 * rem} aria-hidden="true" />{nth ? t('songs.in_queue', { n: nth }) : t('songs.now')}</span>{#if st?.kind === 'preparing' || st?.kind === 'checking'}<span class="m">{t(`order.status.${st.kind}`)}{st.mins ? ` ${t('order.status.mins', { n: st.mins })}` : ''}</span>{/if}{:else if web?.song_id}<span class="m strong">{t('import.in_library')}</span>{:else if !web && isNew(s, today)}<span class="m strong">{t('songs.fresh')}</span>{/if}{#if s.away}<span class="m" title={t('songs.away')}><CloudDownload size={16 * rem} aria-label={t('songs.away')} /></span>{/if}{#if session.isFavorite(s.id)}<span class="m"><Heart size={14 * rem} fill="currentColor" aria-label={t('songs.filter.favorites')} /></span>{/if}<span class={['cut', { none: !s.artist }]}>{s.artist || t('songs.no_artist')}</span>{#if s.duration_ms}<span>{clock(s.duration_ms)}</span>{/if}</small></div>
  {#if best && !(big && open)}<span class="em"><Emblem rank={best.rank} size={(42 + (open ? 0 : 12 * p.near)) * rem} /></span>{/if}
  {#if lib.picking}<span class={['ck', { yes }]}>{#if yes}<Check size={18 * rem} strokeWidth={3} />{/if}</span>{/if}
  <span class="hv"></span><span class="fl"></span>
  {#if big}<svg class="ring" aria-hidden="true"><path d={edge} /></svg>{/if}
</li>

<style>
  li { position: absolute; top: 0; left: 24px; right: calc(-56px * var(--scale)); display: flex; align-items: center; background: #0c0c0f; cursor: pointer; will-change: transform; contain: layout style; animation: in .32s; --u: var(--scale); }
  @keyframes in { from { opacity: 0; } }
  .art { position: absolute; top: 0; bottom: 0; left: 30%; right: calc(56px * var(--u) + var(--x)); overflow: hidden; } img, i { display: block; width: 100%; height: 100%; object-fit: cover; object-position: 50% 30%; filter: brightness(calc(1 - var(--far) * .5)); }
  .side, .side::before, .mid .side::after { content: ''; position: absolute; inset: 0; } .mid .side::before { opacity: calc(1 - var(--n)); } .side::before { background: linear-gradient(90deg, #0c0c0f 30%, rgb(12 12 15 / .9) 38%, rgb(12 12 15 / .74) 54%, rgb(12 12 15 / .3) 66%, transparent 76%); } .side::after { opacity: var(--n); background: linear-gradient(90deg, #0c0c0f 34%, rgb(12 12 15 / .86) 54%, rgb(12 12 15 / .4) 66%, transparent 80%); }
  /* 左邊的圓角與斜邊由整列的外框切出來；右邊是一條直的斜線，直接接上列的底色 */
  .lv { position: absolute; left: 0; top: 0; bottom: 0; width: calc(var(--l) + var(--s)); clip-path: polygon(0 0, 100% 0, calc(100% - var(--s)) 100%, 0 100%); display: grid; place-items: center; font-weight: 900; font-size: calc((24px + 10px * var(--n)) * var(--u)); line-height: 1; letter-spacing: -.02em; } .narrow .lv { font-size: calc((20px + 6px * var(--n)) * var(--u)); } .lv.wait, .lv.plain { background: #2b2b31; color: #d4d4da; font-size: var(--t-xs); font-weight: 700; letter-spacing: 0; } .lv.plain { background: #ececf0; color: #111; font-size: calc((16px + 5px * var(--n)) * var(--u)); font-weight: 900; } .narrow .lv.plain { font-size: calc((14px + 4px * var(--n)) * var(--u)); }
  .txt { position: relative; min-width: 0; margin-left: calc(var(--l) + var(--s) + 14px * var(--u)); width: calc(54% - var(--l) - var(--s) - 14px * var(--u)); } .open.on .txt { width: calc(66% - var(--l) - var(--s)); } .open .txt { transform: translateY(calc(var(--n) * (47px * var(--u) - var(--h) / 2))); }
  .txt b { display: block; font-size: calc((19px + 9px * var(--n)) * var(--u)); font-weight: 700; line-height: 1.3; } .on .txt b { font-weight: 900; } small { display: flex; align-items: center; gap: calc(12px * var(--u)); font-size: calc((14px + 2px * var(--n)) * var(--u)); line-height: 1.4; color: rgb(255 255 255 / .8); white-space: nowrap; } .m :global(svg) { flex: none; } .m { display: inline-flex; align-items: center; gap: 5px; } .strong { color: #fff; font-weight: 700; } .none { color: var(--ink-3); }
  .em { position: absolute; left: 56%; }
  .ck { position: absolute; left: calc(var(--l) + var(--s) - 12px); top: calc(50% - 15px * var(--u)); display: grid; place-items: center; width: calc(30px * var(--u)); height: calc(30px * var(--u)); border-radius: 50%; border: 2px solid #fff; background: rgb(7 7 9 / .7); } .ck.yes { background: var(--accent); border-color: var(--accent); color: var(--on-accent); } li:has(.ck) .txt { padding-left: calc(34px * var(--u)); }
  /* 滑過時馬上亮，離開後慢慢暗下來 */
  .hv, .fl { position: absolute; inset: 0; background: #fff; opacity: 0; pointer-events: none; } .hv { transition: opacity .8s var(--ease); } li:hover:not(.on) .hv { opacity: .09; transition-duration: .1s; } li:hover:not(.on) .txt b { text-decoration: underline; text-underline-offset: 4px; text-decoration-thickness: 1px; }
  /* 線的外半邊會被外框切掉，留下 3px 沿著圓角與斜邊 */
  .ring { position: absolute; inset: 0; width: 100%; height: 100%; display: none; pointer-events: none; } .ring path { fill: none; stroke: #fff; stroke-width: 6px; } :global(ul:focus-visible) .ring { display: block; }

  @media (max-width: 1700px) { .side::after { background: linear-gradient(90deg, #0c0c0f 34%, rgb(12 12 15 / .82) 60%, rgb(12 12 15 / .62) 76%, rgb(12 12 15 / .2) 87%, transparent 94%); } .txt { width: calc(48% - var(--l) - var(--s) - 14px * var(--u)); } .em { left: 50%; } }
  .narrow .txt { width: calc(64% - var(--l) - var(--s)); } .narrow .side::before, .narrow .side::after { background: linear-gradient(90deg, #0c0c0f 40%, rgb(12 12 15 / .93) 60%, rgb(12 12 15 / .4) 76%, transparent 90%); } .narrow .txt b { font-size: calc((19px + 2px * var(--n)) * var(--u)); } .narrow .em { left: 66%; }
  /* 網路上的標題通常很長，也沒有評級要讓位 */
  .web .txt, .web.open.on .txt { width: calc(74% - var(--l) - var(--s)); } .web .side::before, .web.mid .side::after { background: linear-gradient(90deg, #0c0c0f 40%, rgb(12 12 15 / .86) 64%, rgb(12 12 15 / .5) 78%, rgb(12 12 15 / .1) 90%); }
  @media (max-height: 520px) { .txt b { font-size: 19px; } li:not(.on) .em { display: none; } }
</style>
