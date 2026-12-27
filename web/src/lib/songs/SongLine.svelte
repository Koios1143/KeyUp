<!--
  One song in a list: cover, title, your rank and the artist, difficulty. With enough width, the
  rank and length move to the right. The outer layer decides whether it is a button.
-->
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
    /** Cover size in px */
    size?: number;
    /** Defaults to your best rank; null hides it */
    rank?: R | null;
    /** Text of the second line, the artist by default; null hides the line */
    note?: string | null;
    /** Song length, omitted entirely when it does not fit */
    length?: boolean;
    /**
     * Difficulty; songs from the internet have none. With `inline` it follows the length, leaving
     * the right side for buttons
     */
    level?: boolean | 'inline';
    /** At most two lines of title; video titles are usually long */
    wrap?: boolean;
    /** Overlaid on the cover */
    over?: Snippet;
    /** Third line, such as processing progress */
    children?: Snippet;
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
  /* When the length does not fit, it wraps to an invisible second line instead of showing half */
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
  /* Difficulty must be visible on every song, so the artist name gets shorter instead */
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
