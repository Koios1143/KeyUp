<!-- 桌機清單的一列，有四種樣式：難度是染色的封面、純色塊、放大的數字，或封面在左、難度在右。鍵盤操作由整個清單處理。 -->
<script lang="ts">
  import { Check, CloudDownload, Heart, ListMusic } from '@lucide/svelte';
  import { fileUrl, type Song } from '@/lib/api';
  import type { SongRow } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { mine } from '@/lib/songs/best.svelte';
  import Emblem from '@/lib/songs/Emblem.svelte';
  import { difficulty, levelColor, levelText, levelTint } from '@/lib/songs/level';
  import { strip } from '@/lib/songs/plate';
  import { skin } from '@/lib/state/skin.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { clock } from '@/lib/ui/format';
  import { statusOf } from '@/app/queue/spots';
  import { isNew } from './extra';
  import { lib } from './library.svelte';
  import { lead, ticks } from './look';
  import { hitOf, online } from './online.svelte';

  export type Place = {
    x: number;
    y: number;
    h: number;
    /** 離選取多遠，0 到 1 */ far: number;
    /** 離中央多近，1 是正中央；大小跟著它連續變化，不會突然跳一下 */ near: number;
    /** 右邊要往左讓開多少 px，不被右下角的按鈕蓋住 */ dodge?: number;
  };
  let {
    song: s,
    on,
    open,
    narrow,
    place: p,
    rem,
    at,
    today,
    look = skin.look.theme.song_row,
    sample = false,
    onclick,
    cover = $bindable(),
  }: {
    song: Song;
    on: boolean;
    /** 選中的列展開 */ open: boolean;
    narrow: boolean;
    place: Place;
    rem: number;
    /** 待唱第幾首，0 是正在播放 */ at: number | undefined;
    today: number;
    look?: SongRow;
    /** 設定頁的預覽，不是清單的選項 */ sample?: boolean;
    onclick?: () => void;
    cover?: HTMLElement;
  } = $props();
  let box = $state<HTMLElement>();
  const web = $derived(hitOf(s)),
    spot = $derived(web ? online.spot(web) : null),
    nth = $derived(web ? spot?.at : at),
    st = $derived(spot?.at ? statusOf(spot.item, online.jobFor(spot)) : null);
  const best = $derived(mine.best.get(s.id)?.score),
    diff = $derived(difficulty(s)),
    tone = $derived(levelColor(s.difficulty ?? 1)),
    yes = $derived(lib.picking && lib.picked.has(s.id)),
    big = $derived(p.near > 0.5);
  // 外框與焦點框用同一條線。寬度往右超出畫面。
  const h = $derived(Math.round(p.h * 10) / 10),
    slant = $derived(h * 0.2),
    radius = $derived(skin.look.theme.radius_px * rem),
    block = $derived(lead(look, p.near, narrow, p.h / rem) * rem);
  const [whole, part] = $derived(diff?.text.split('.') ?? []),
    art = $derived(s.cover ? fileUrl(s.id, s.cover.path) : null);
  const edge = $derived(strip(4000, h, slant, radius));
  $effect(() => {
    if (on && box) cover = box;
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<li
  data-skin="song-row"
  data-look={look}
  id={sample ? undefined : `opt-${s.id}`}
  data-song={s.id}
  role={sample ? undefined : 'option'}
  aria-selected={sample ? undefined : lib.picking ? yes : on}
  class={[look, { on: big, mid: p.near > 0, open, narrow, web }]}
  style:height="{h}px"
  style:clip-path="path('{edge}')"
  style:--h="{h}px"
  style:--s="{slant}px"
  style:--l="{block}px"
  style:transform="translate3d({p.x}px, calc({p.y}px - 50%), 0)"
  style:--x="{p.x}px"
  style:--far={p.far}
  style:--n={Math.round(p.near * 200) / 200}
  style:--dodge="{p.dodge ?? 0}px"
  style:--c={s.color}
  {onclick}
>
  <span class="art" data-skin="song-cover" bind:this={box}>
    {#if art}<img
        src={art}
        alt=""
        decoding="async"
        draggable="false"
        referrerpolicy="no-referrer"
      />{:else}<i style:background={s.color ?? '#2a2a30'}></i>{/if}
  </span><span class="side"></span>
  {#if web}<span class="lv wait">{t('songs.web.tag')}</span>{:else if s.mode === 'simple'}<span
      class="lv plain"
      title={t('import.simple_hint')}
    >
      {t('import.simple_tag')}
    </span>{:else if !s.readiness.stems}<span class="lv wait">
      {t('songs.not_ready')}
    </span>{:else if diff}<span
      class="lv num"
      data-skin="song-level"
      style:background={look === 'block'
        ? tone.bg
        : look === 'tinted'
          ? levelTint(s.difficulty!)
          : undefined}
      style:color={look === 'block'
        ? tone.ink
        : look === 'tinted'
          ? '#fff'
          : `rgb(${levelText(s.difficulty!).join(' ')})`}
      title={t('songs.difficulty')}
    >
      {#if look === 'tinted' && art}<img
          class="dye"
          src={art}
          alt=""
          decoding="async"
          draggable="false"
          referrerpolicy="no-referrer"
        />{/if}<span class="sr">{t('songs.difficulty')} {diff.text}</span><b aria-hidden="true">
        {#if look === 'tinted' || look === 'number'}{whole}{#if part}<small>
              .{part}
            </small>{/if}{:else}{diff.text}{/if}
      </b>{#if look === 'cover'}<span class="ticks" aria-hidden="true">
          {#each ticks(s.difficulty!) as f, i (i)}<i><u style:width="{f * 100}%"></u></i>{/each}
        </span>{/if}
    </span>{:else}<span class="lv wait" title={t('songs.difficulty')}>–</span>{/if}
  <div class="txt">
    <b class="cut" data-skin="song-title">{s.title}</b>
    <small class="num">
      {#if nth !== undefined}<span class="m strong">
          <ListMusic size={15 * rem} aria-hidden="true" />{nth
            ? t('songs.in_queue', { n: nth })
            : t('songs.now')}
        </span>{#if st?.kind === 'preparing' || st?.kind === 'checking'}<span class="m">
            {t(`order.status.${st.kind}`)}{st.mins
              ? ` ${t('order.status.mins', { n: st.mins })}`
              : ''}
          </span>{/if}{:else if web?.song_id}<span class="m strong">
          {t('import.in_library')}
        </span>{:else if !web && isNew(s, today)}<span class="m strong">
          {t('songs.fresh')}
        </span>{/if}{#if s.away}<span class="m" title={t('songs.away')}>
          <CloudDownload size={16 * rem} aria-label={t('songs.away')} />
        </span>{/if}{#if session.isFavorite(s.id)}<span class="m">
          <Heart size={14 * rem} fill="currentColor" aria-label={t('songs.filter.favorites')} />
        </span>{/if}<span data-skin="song-artist" class={['cut', { none: !s.artist }]}>
        {s.artist || t('songs.no_artist')}
      </span>{#if s.duration_ms}<span>{clock(s.duration_ms)}</span>{/if}
    </small>
  </div>
  {#if best && !(big && open)}<span class="em">
      <Emblem rank={best.rank} size={(42 + (open ? 0 : 12 * p.near)) * rem} />
    </span>{/if}
  {#if lib.picking}<span class={['ck', { yes }]}>
      {#if yes}<Check size={18 * rem} strokeWidth={3} />{/if}
    </span>{/if}
  <span class="hv"></span><span class="fl"></span>
  {#if big}<svg class="ring" aria-hidden="true"><path d={edge} /></svg>{/if}
</li>

<style>
  li {
    position: absolute;
    top: 0;
    left: 24px;
    right: calc(-56px * var(--scale));
    display: flex;
    align-items: center;
    background: #0c0c0f;
    cursor: pointer;
    will-change: transform;
    contain: layout style;
    animation: in 0.32s;
    --u: var(--scale);
  }
  @keyframes in {
    from {
      opacity: 0;
    }
  }
  .art {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 30%;
    right: calc(56px * var(--u) + var(--x));
    overflow: hidden;
  }
  .art img,
  .art i {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: 50% 30%;
    filter: brightness(calc(1 - var(--far) * 0.5));
  }
  .side,
  .side::before,
  .mid .side::after {
    content: '';
    position: absolute;
    inset: 0;
  }
  .mid .side::before {
    opacity: calc(1 - var(--n));
  }
  .side::before {
    background: linear-gradient(
      90deg,
      #0c0c0f 30%,
      rgb(12 12 15 / 0.9) 38%,
      rgb(12 12 15 / 0.74) 54%,
      rgb(12 12 15 / 0.3) 66%,
      transparent 76%
    );
  }
  .side::after {
    opacity: var(--n);
    background: linear-gradient(
      90deg,
      #0c0c0f 34%,
      rgb(12 12 15 / 0.86) 54%,
      rgb(12 12 15 / 0.4) 66%,
      transparent 80%
    );
  }
  /* 左邊的圓角與斜邊由整列的外框切出來；右邊是一條直的斜線，直接接上列的底色 */
  .lv {
    position: absolute;
    left: 0;
    top: 0;
    bottom: 0;
    width: calc(var(--l) + var(--s));
    clip-path: polygon(0 0, 100% 0, calc(100% - var(--s)) 100%, 0 100%);
    display: grid;
    place-items: center;
    font-weight: 900;
    font-size: calc((24px + 10px * var(--n)) * var(--u));
    line-height: 1;
    letter-spacing: -0.02em;
  }
  .narrow .lv {
    font-size: calc((20px + 6px * var(--n)) * var(--u));
  }
  .lv.wait,
  .lv.plain {
    background: #2b2b31;
    color: #d4d4da;
    font-size: var(--t-xs);
    font-weight: 700;
    letter-spacing: 0;
  }
  .lv.plain {
    background: #ececf0;
    color: #111;
    font-size: calc((16px + 5px * var(--n)) * var(--u));
    font-weight: 900;
  }
  .narrow .lv.plain {
    font-size: calc((14px + 4px * var(--n)) * var(--u));
  }
  .txt {
    position: relative;
    min-width: 0;
    margin-left: calc(var(--l) + var(--s) + 14px * var(--u));
    width: calc(54% - var(--l) - var(--s) - 14px * var(--u));
  }
  .open.on .txt {
    width: calc(66% - var(--l) - var(--s));
  }
  .open .txt {
    transform: translateY(calc(var(--n) * (47px * var(--u) - var(--h) / 2)));
  }
  .txt b {
    display: block;
    font-size: calc((19px + 9px * var(--n)) * var(--u));
    font-weight: 700;
    line-height: 1.3;
  }
  .on .txt b {
    font-weight: 900;
  }
  small {
    display: flex;
    align-items: center;
    gap: calc(12px * var(--u));
    font-size: calc((14px + 2px * var(--n)) * var(--u));
    line-height: 1.4;
    color: rgb(255 255 255 / 0.8);
    white-space: nowrap;
  }
  .m :global(svg) {
    flex: none;
  }
  .m {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .strong {
    color: #fff;
    font-weight: 700;
  }
  .none {
    color: var(--ink-3);
  }
  .em {
    position: absolute;
    left: 56%;
  }
  .ck {
    position: absolute;
    left: calc(var(--l) + var(--s) - 12px);
    top: calc(50% - 15px * var(--u));
    display: grid;
    place-items: center;
    width: calc(30px * var(--u));
    height: calc(30px * var(--u));
    border-radius: 50%;
    border: 2px solid #fff;
    background: rgb(7 7 9 / 0.7);
  }
  .ck.yes {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--on-accent);
  }
  li:has(.ck) .txt {
    padding-left: calc(34px * var(--u));
  }
  /* 滑過時馬上亮，離開後慢慢暗下來 */
  .hv,
  .fl {
    position: absolute;
    inset: 0;
    background: #fff;
    opacity: 0;
    pointer-events: none;
  }
  .hv {
    transition: opacity 0.8s var(--ease);
  }
  li:hover:not(.on) .hv {
    opacity: 0.09;
    transition-duration: 0.1s;
  }
  li:hover:not(.on) .txt b {
    text-decoration: underline;
    text-underline-offset: 4px;
    text-decoration-thickness: 1px;
  }
  /* 線的外半邊會被外框切掉，留下 3px 沿著圓角與斜邊 */
  .ring {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    display: none;
    pointer-events: none;
  }
  .ring path {
    fill: none;
    stroke: #fff;
    stroke-width: 6px;
  }
  :global(ul:focus-visible) .ring {
    display: block;
  }

  @media (max-width: 1700px) {
    .side::after {
      background: linear-gradient(
        90deg,
        #0c0c0f 34%,
        rgb(12 12 15 / 0.82) 60%,
        rgb(12 12 15 / 0.62) 76%,
        rgb(12 12 15 / 0.2) 87%,
        transparent 94%
      );
    }
    .txt {
      width: calc(48% - var(--l) - var(--s) - 14px * var(--u));
    }
    .em {
      left: 50%;
    }
  }
  .narrow .txt {
    width: calc(64% - var(--l) - var(--s));
  }
  .narrow .side::before,
  .narrow .side::after {
    background: linear-gradient(
      90deg,
      #0c0c0f 40%,
      rgb(12 12 15 / 0.93) 60%,
      rgb(12 12 15 / 0.4) 76%,
      transparent 90%
    );
  }
  .narrow .txt b {
    font-size: calc((19px + 2px * var(--n)) * var(--u));
  }
  .narrow .em {
    left: 66%;
  }
  /* 網路上的標題通常很長，也沒有評級要讓位 */
  .web .txt,
  .web.open.on .txt {
    width: calc(74% - var(--l) - var(--s));
  }
  .web .side::before,
  .web.mid .side::after {
    background: linear-gradient(
      90deg,
      #0c0c0f 40%,
      rgb(12 12 15 / 0.86) 64%,
      rgb(12 12 15 / 0.5) 78%,
      rgb(12 12 15 / 0.1) 90%
    );
  }
  @media (max-height: 520px) {
    .txt b {
      font-size: 19px;
    }
    li:not(.on) .em {
      display: none;
    }
  }

  /* 看得見的寬度：右邊有一截在畫面外，離中央越遠推得越多。窄的時候文字與評級都從這裡算 */
  li {
    --see: calc(100% - 56px * var(--u) - var(--x));
  }
  .txt {
    max-width: calc(var(--see) - var(--l) - var(--s) - 28px * var(--u));
  }
  .narrow .em {
    left: auto;
    right: calc((56px + 14px) * var(--u) + var(--x) + var(--dodge));
  }
  .narrow:has(.em) .txt {
    max-width: calc(var(--see) - var(--l) - var(--s) - (28px + 62px) * var(--u));
  }

  /* 染色封面：整列鋪滿封面，難度那一塊是同一張封面染上難度的顏色 */
  .tinted .art {
    left: 0;
  }
  .tinted .side::before {
    background: linear-gradient(
      90deg,
      rgb(8 8 10 / 0.82) 10%,
      rgb(8 8 10 / 0.74) 46%,
      rgb(8 8 10 / 0.12) 74%
    );
  }
  .tinted .side::after {
    background: linear-gradient(
      90deg,
      rgb(8 8 10 / 0.86) 10%,
      rgb(8 8 10 / 0.76) 64%,
      rgb(8 8 10 / 0.3) 92%
    );
  }
  .tinted:not(.narrow, .open.on, .web) .txt {
    width: calc(var(--see) - var(--l) - var(--s) - (28px + 40px + 62px) * var(--u) - var(--dodge));
    max-width: 62%;
  }
  .tinted .lv {
    overflow: hidden;
    isolation: isolate;
  }
  .dye {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: 50% 30%;
    filter: grayscale(1) contrast(1.2) brightness(1.3);
    mix-blend-mode: multiply;
    opacity: 0.5;
  }
  .tinted .lv b,
  .number .lv b {
    position: relative;
    font-size: calc((38px + 20px * var(--n)) * var(--u));
    letter-spacing: -0.04em;
  }
  .lv small {
    display: inline;
    font-size: 0.56em;
    line-height: 1;
    letter-spacing: 0;
    color: inherit;
  }
  .narrow:is(.tinted, .number) .lv b {
    font-size: calc((30px + 8px * var(--n)) * var(--u));
  }
  :is(.tinted, .number):not(.narrow) .em {
    left: auto;
    right: calc((56px + 40px) * var(--u) + var(--x) + var(--dodge));
  }

  /* 大數字：深色底，封面沿著斜線切齊 */
  .number {
    --cut: 58%;
  }
  .number.on.open {
    --cut: 62%;
  }
  .number.narrow {
    --cut: 66%;
  }
  .number.web {
    --cut: 78%;
  }
  .number .art {
    left: var(--cut);
    clip-path: polygon(var(--s) 0, 100% 0, 100% 100%, 0 100%);
  }
  .number .side,
  .cover .side {
    display: none;
  }
  .number .lv {
    left: calc(var(--s) * 0.5);
    width: calc(var(--l) + var(--s) * 0.5);
    clip-path: none;
  }
  .number :is(.lv.wait, .lv.plain) {
    background: none;
    color: #fff;
  }
  .number .lv b {
    font-size: calc((48px + 34px * var(--n)) * var(--u));
    letter-spacing: -0.05em;
  }
  .number .lv small {
    font-size: 0.5em;
  }
  .number .ck {
    left: calc(var(--l) + var(--s));
  }
  li.number:has(.ck) .txt {
    padding-left: calc(44px * var(--u));
  }
  .number .txt,
  .number.open.on .txt,
  .number.web .txt {
    width: calc(var(--cut) - var(--l) - var(--s) - 26px * var(--u));
  }

  /* 封面在左：難度與刻度靠右對齊，底色帶一點封面的顏色 */
  .cover {
    background: color-mix(in oklab, var(--c, #2a2a30) 15%, #0c0c0f);
  }
  .cover .art {
    left: 0;
    right: auto;
    width: calc(var(--l) + var(--s));
    clip-path: polygon(0 0, 100% 0, calc(100% - var(--s)) 100%, 0 100%);
  }
  .cover .lv {
    left: auto;
    right: calc((56px + 40px) * var(--u) + var(--x) + var(--dodge));
    width: auto;
    clip-path: none;
    place-content: center end;
    justify-items: end;
    gap: calc((6px + 2px * var(--n)) * var(--u));
  }
  .cover.narrow .lv {
    right: calc((56px + 16px) * var(--u) + var(--x) + var(--dodge));
  }
  .cover .lv b {
    font-size: calc((27px + 13px * var(--n)) * var(--u));
  }
  .cover.narrow .lv b {
    font-size: calc(24px * var(--u));
  }
  .cover.open .lv {
    bottom: auto;
    height: calc(var(--h) + (92px * var(--u) - var(--h)) * var(--n));
  }
  .cover .lv.wait {
    background: none;
  }
  .cover .lv.plain {
    background: none;
    color: #fff;
  }
  .ticks {
    display: flex;
    gap: calc(3px * var(--u));
  }
  .ticks i {
    width: calc((7px + 2px * var(--n)) * var(--u));
    height: calc((11px + 4px * var(--n)) * var(--u));
    border-radius: 1.5px;
    background: rgb(255 255 255 / 0.17);
    transform: skewX(-11.3deg);
    overflow: hidden;
  }
  .ticks u {
    display: block;
    height: 100%;
    background: currentColor;
  }
  .narrow .ticks i {
    width: calc(4px * var(--u));
    height: calc(8px * var(--u));
  }
  .narrow .ticks {
    gap: calc(2px * var(--u));
  }
  .cover .txt,
  .cover.open.on .txt,
  .cover.web .txt {
    flex: 1;
    width: auto;
    max-width: none;
    margin-right: calc((56px + var(--res)) * var(--u) + var(--x) + var(--dodge));
  }
  .cover {
    --res: 232px;
  }
  .cover.narrow {
    --res: 96px;
  }
  .cover.narrow:has(.em) {
    --res: 158px;
  }
  .cover.on.open {
    --res: 180px;
  }
  .cover.web {
    --res: 130px;
  }
  .cover:not(.narrow) .em {
    left: auto;
    right: calc((56px + 40px + 118px) * var(--u) + var(--x) + var(--dodge));
  }
  .cover.narrow .em {
    right: calc((56px + 16px + 74px) * var(--u) + var(--x) + var(--dodge));
  }
</style>
