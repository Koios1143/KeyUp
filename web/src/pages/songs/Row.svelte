<!-- 桌機清單的一列，外觀由 look 決定。鍵盤操作由整個清單處理。 -->
<script lang="ts">
  import { Check, Heart, ListMusic } from '@lucide/svelte';
  import { fileUrl, type Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import Cover from '@/lib/ui/Cover.svelte';
  import { clock } from '@/lib/ui/format';
  import Emblem from './Emblem.svelte';
  import { difficulty, isNew } from './extra';
  import { levelColor } from './level';
  import { lib } from './library.svelte';
  import { look } from './look';

  export type Place = { x: number; y: number; h: number; /** 離選取多遠，0 到 1 */ far: number };
  let { song: s, on, open, place: p, rem, at, today, onclick, cover = $bindable() }: { song: Song; on: boolean; /** 選中的列展開 */ open: boolean; place: Place; rem: number; /** 待唱第幾首，0 是正在播放 */ at: number | undefined; today: number; onclick: () => void; cover?: HTMLElement } = $props();
  let box = $state<HTMLElement>();
  const best = $derived(lib.best.get(s.id)?.score), diff = $derived(difficulty(s)), tone = $derived(levelColor(s.difficulty ?? 1)), yes = $derived(lib.picking && lib.picked.has(s.id));
  $effect(() => { if (on && box) cover = box; });
</script>

{#snippet level()}{#if !s.readiness.stems}<span class="lv wait">{t('songs.not_ready')}</span>{:else if diff}<span class="lv num" style:background={tone.bg} style:color={tone.ink} title={t('songs.difficulty')}><span class="sr">{t('songs.difficulty')} </span>{diff.text}</span>{:else}<span class="lv wait" title={t('songs.difficulty')}>–</span>{/if}{/snippet}
{#snippet text()}
  <div class="txt"><b class="cut">{s.title}</b>
    <small class="num">{#if at !== undefined}<span class="m strong"><ListMusic size={15 * rem} aria-hidden="true" />{at ? t('songs.in_queue', { n: at }) : t('songs.now')}</span>{:else if isNew(s, today)}<span class="m strong">{t('songs.fresh')}</span>{/if}{#if session.isFavorite(s.id)}<span class="m"><Heart size={14 * rem} fill="currentColor" aria-label={t('songs.filter.favorites')} /></span>{/if}<span class={['cut', { none: !s.artist }]}>{s.artist || t('songs.no_artist')}</span><span>{clock(s.duration_ms)}</span></small></div>
{/snippet}

<!-- svelte-ignore a11y_click_events_have_key_events -->
<li id="opt-{s.id}" role="option" aria-selected={lib.picking ? yes : on} class={[look, { on, open: on && open }]} style:height="{p.h}px" style:--h="{p.h}px" style:transform="translate3d({p.x}px, calc({p.y}px - 50%), 0)" style:--x="{p.x}px" style:--far={p.far} {onclick}>
  {#if look === 'a'}
    <span class="art" bind:this={box}>{#if s.cover}<img src={fileUrl(s.id, s.cover.path)} alt="" decoding="async" draggable="false" />{:else}<i style:background={s.color ?? '#2a2a30'}></i>{/if}</span><span class="side"></span>
    {@render level()}{@render text()}{#if best && !(on && open)}<span class="em"><Emblem rank={best.rank} size={(on ? 54 : 42) * rem} /></span>{/if}
  {:else}
    <span class="cv" bind:this={box}><Cover song={s} wide /></span>{@render text()}<span class="end">{#if best}<Emblem rank={best.rank} size={(on ? 46 : 36) * rem} />{/if}{@render level()}</span>
  {/if}
  {#if lib.picking}<span class={['ck', { yes }]}>{#if yes}<Check size={18 * rem} strokeWidth={3} />{/if}</span>{/if}
</li>

<style>
  li { position: absolute; top: 0; left: 0; right: 0; cursor: pointer; will-change: transform; contain: layout style; --u: var(--scale); }
  .txt { min-width: 0; } .txt b { display: block; font-size: calc(19px * var(--u)); font-weight: 700; line-height: 1.3; } small { display: flex; align-items: center; gap: calc(12px * var(--u)); font-size: var(--t-xs); line-height: 1.4; color: rgb(255 255 255 / .8); white-space: nowrap; } .m { display: inline-flex; align-items: center; gap: 5px; } .strong { color: #fff; font-weight: 700; } .none { color: var(--ink-3); }
  .on .txt b { font-size: calc(28px * var(--u)); font-weight: 900; line-height: 1.24; } .on small { font-size: var(--t); }
  .lv { display: grid; place-items: center; font-weight: 900; line-height: 1; letter-spacing: -.02em; } .wait { background: #2b2b31; color: #d4d4da; font-size: var(--t-xs); font-weight: 700; letter-spacing: 0; }
  .ck { position: absolute; display: grid; place-items: center; width: calc(30px * var(--u)); height: calc(30px * var(--u)); border-radius: 50%; border: 2px solid #fff; background: rgb(7 7 9 / .7); } .ck.yes { background: var(--accent); border-color: var(--accent); color: var(--on-accent); }

  /* a：左邊是難度色塊與暗面，封面在右邊清楚露出 */
  .a { --s: calc(var(--h) * .2); --l: calc(66px * var(--u)); left: 24px; right: calc(-56px * var(--u)); background: #0c0c0f; clip-path: polygon(var(--s) 0, 100% 0, 100% 100%, 0 100%); display: flex; align-items: center; }
  .a .art { position: absolute; top: 0; bottom: 0; left: 30%; right: calc(56px * var(--u) + var(--x)); overflow: hidden; } .a img, .a i { display: block; width: 100%; height: 100%; object-fit: cover; object-position: 50% 30%; filter: brightness(calc(1 - var(--far) * .5)); }
  .a .side { position: absolute; inset: 0; background: linear-gradient(90deg, #0c0c0f 30%, rgb(12 12 15 / .9) 38%, rgb(12 12 15 / .74) 54%, rgb(12 12 15 / .3) 66%, transparent 76%); }
  .a .lv { position: absolute; left: 0; top: 0; bottom: 0; width: calc(var(--l) + var(--s)); clip-path: polygon(var(--s) 0, 100% 0, calc(100% - var(--s)) 100%, 0 100%); font-size: calc(24px * var(--u)); } .a .wait { font-size: var(--t-xs); }
  .a .txt { position: relative; margin-left: calc(var(--l) + var(--s) + 14px * var(--u)); width: calc(54% - var(--l) - var(--s) - 14px * var(--u)); }
  .a .em { position: absolute; left: 56%; }
  .a:hover:not(.on) { background: #1d1d22; } .a:hover:not(.on) .side { opacity: .8; }
  .a.on { --l: calc(82px * var(--u)); } .a.on .lv { font-size: calc(34px * var(--u)); } .a.open { align-items: flex-start; } .a.open .txt { margin-top: calc(18px * var(--u)); } .a.on .side { background: linear-gradient(90deg, #0c0c0f 34%, rgb(12 12 15 / .92) 58%, rgb(12 12 15 / .78) 70%, rgb(12 12 15 / .3) 84%, transparent 94%); } .a.on .txt { width: calc(66% - var(--l) - var(--s)); }
  .a .ck { left: calc(var(--l) + var(--s) - 12px); top: calc(50% - 15px * var(--u)); } .a:has(.ck) .txt { padding-left: calc(34px * var(--u)); }
  :global(ul:focus-visible) .a.on::after { content: ''; position: absolute; inset: 0; border: 3px solid #fff; }

  /* b：封面在左，文字與數字都在固定的位置 */
  .b { left: 28px; display: flex; align-items: center; gap: calc(18px * var(--u)); padding: 0 calc(var(--gut) + 142px * var(--u)) 0 calc(8px * var(--u)); border-radius: calc(10px * var(--u)) 0 0 calc(10px * var(--u)); }
  .b .cv { height: calc(100% - 16px * var(--u)); aspect-ratio: 16 / 9; flex: none; } .b .cv :global(span) { height: 100%; width: 100% !important; border-radius: calc(6px * var(--u)); } .b .cv :global(img) { object-position: 50% 30%; }
  .b .txt { flex: 1; } .b .end { display: flex; align-items: center; justify-content: flex-end; gap: calc(16px * var(--u)); } .b .lv { min-width: calc(54px * var(--u)); height: calc(32px * var(--u)); padding: 0 8px; border-radius: 99px; font-size: calc(18px * var(--u)); } .b .wait { font-size: var(--t-xs); }
  .b:hover:not(.on) { background: rgb(255 255 255 / .06); } .b.on { background: rgb(255 255 255 / .13); } .b.on .lv { height: calc(42px * var(--u)); min-width: calc(70px * var(--u)); font-size: calc(24px * var(--u)); } .b.on .txt b { white-space: normal; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; }
  .b .ck { left: calc(16px * var(--u)); top: calc(16px * var(--u)); } :global(ul:focus-visible) .b.on { outline: 3px solid #fff; outline-offset: -3px; }

  @media (max-width: 1700px) { .a.on .side { background: linear-gradient(90deg, #0c0c0f 40%, rgb(12 12 15 / .9) 70%, rgb(12 12 15 / .74) 82%, transparent); } .b { padding-right: var(--gut); } }
  @media (max-width: 1100px) { .a { --l: 54px; } .a.on { --l: 62px; } .a .lv { font-size: 20px; } .a.on .lv { font-size: 26px; } .a .txt { width: calc(64% - var(--l) - var(--s)); } .a .side { background: linear-gradient(90deg, #0c0c0f 40%, rgb(12 12 15 / .93) 60%, rgb(12 12 15 / .4) 76%, transparent 90%); } .on .txt b { font-size: 21px; } .a .em { left: 66%; } .b { gap: 12px; } .b .end { gap: 8px; flex-direction: column-reverse; } .b .lv { height: 26px; } .b.on .cv { height: 96px; } }
  @media (max-height: 520px) { .on .txt b { font-size: 19px; } li:not(.on) .em, .b:not(.on) .end > :global(svg) { display: none; } .b:not(.on) { padding-right: calc(var(--gut) + 84px); } .b .end { flex-direction: row; } .b.on .cv { height: 68px; } .b.on .lv { height: 32px; min-width: 50px; font-size: 18px; } }
</style>
