<!-- 清單裡的一首歌：封面、歌名、自己的評級與歌手、難度。空間夠寬時評級與長度移到右邊。外層決定是不是按鈕。 -->
<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { Rank as R } from '@/lib/api/types';
  import type { Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { CloudDownload } from '@lucide/svelte';
  import Cover from '@/lib/ui/Cover.svelte';
  import { clock } from '@/lib/ui/format';
  import Rank from '@/lib/ui/Rank.svelte';
  import { mine } from './best.svelte';
  import Emblem from './Emblem.svelte';
  import Level from './Level.svelte';
  let {
    song: s,
    size = 48,
    rank = mine.rank(s.id),
    note = s.artist || t('songs.no_artist'),
    length = true,
    level = true,
    wrap = false,
    over,
    children,
  }: {
    song: Song;
    /** 封面 px */ size?: number;
    /** 預設是自己的最佳評級；null 不顯示 */ rank?: R | null;
    /** 第二行的文字，預設是歌手；null 不顯示這一行 */ note?: string | null;
    /** 歌曲長度，放不下時整個省略 */ length?: boolean;
    /** 難度；網路上的歌沒有。`inline` 寫在長度後面，右邊留給按鈕 */ level?: boolean | 'inline';
    /** 歌名最多兩行；影片標題通常很長 */ wrap?: boolean;
    /** 蓋在封面上 */ over?: Snippet;
    /** 第三行，例如處理進度 */ children?: Snippet;
  } = $props();
</script>

<span data-skin="song-line" class={['line', { big: size > 60, wrap, inline: level === 'inline' }]}>
  <span class="cv"><Cover song={s} {size} />{@render over?.()}</span>
  <span class="txt">
    <b class="cut" data-skin="song-title">{s.title}</b>{#if note !== null}<small class="num">
        <span class="cut">
          {#if rank}<i class="r">
              <span class="sr">{t('songs.best')} </span><Rank {rank} size={15} />
            </i>{/if}{#if s.away}<i class="aw" title={t('songs.away')}>
              <CloudDownload size={16} aria-label={t('songs.away')} />
            </i>{/if}{note}
        </span>{#if length}<span class="len">
            {clock(s.duration_ms)}
          </span>{/if}{#if level === 'inline'}<span class="il"><Level song={s} /></span>{/if}
      </small>{/if}{@render children?.()}
  </span>
  {#if rank}<span class="em" aria-hidden="true"><Emblem {rank} size={30} /></span>{/if}
  {#if length}<span class="num far">{clock(s.duration_ms)}</span>{/if}
  {#if level}<span class="lv"><Level song={s} /></span>{/if}
</span>

<style>
  .aw {
    display: inline-block;
    margin-right: 6px;
    vertical-align: -3px;
    line-height: 0;
  }
  .line {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 12px;
    text-align: left;
    container-type: inline-size;
  }
  .cv {
    position: relative;
    flex: none;
  }
  .cv :global(img) {
    object-position: 50% 30%;
  }
  .txt {
    flex: 1;
    min-width: 0;
  }
  .txt > b {
    display: block;
    font-weight: 700;
    line-height: 1.4;
  }
  .r {
    margin-right: 7px;
    font-style: normal;
  }
  /* 長度放不下時換到看不見的第二行，不會只露出一半 */
  small {
    display: flex;
    flex-wrap: wrap;
    column-gap: 10px;
    height: 1.5em;
    line-height: 1.5;
    overflow: hidden;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  small > .cut {
    max-width: 100%;
  }
  .len {
    white-space: nowrap;
  }
  /* 難度每首都要看得到，所以改成歌手名稱變短 */
  .inline small {
    flex-wrap: nowrap;
  }
  .inline small > :not(.cut) {
    flex: none;
  }
  .inline .lv {
    display: none;
  }
  .wrap .txt > b {
    white-space: normal;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow-wrap: anywhere;
  }
  .lv {
    flex: none;
    min-width: 2.1em;
    font-size: calc(18px * var(--scale));
    line-height: 1;
    text-align: right;
  }
  .em,
  .far {
    display: none;
  }
  .big {
    gap: 14px;
  }
  .big .txt > b {
    font-size: 17px;
    line-height: 1.35;
  }
  .big small {
    font-size: 14px;
    color: rgb(255 255 255 / 0.8);
  }
  .big .lv {
    font-size: 19px;
  }
  @container (max-width: 230px) {
    .inline .len {
      display: none;
    }
  }
  @container (min-width: 620px) {
    .r,
    .len,
    .il {
      display: none;
    }
    .inline .lv {
      display: block;
    }
    .em {
      display: block;
      flex: none;
    }
    .far {
      display: block;
      flex: none;
      min-width: 3.6em;
      text-align: right;
      font-size: var(--t-sm);
      color: var(--ink-2);
    }
    .lv {
      min-width: 2.8em;
      font-size: calc(20px * var(--scale));
    }
  }
</style>
