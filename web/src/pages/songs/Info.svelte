<script lang="ts">
  import {
    BookmarkPlus,
    Ellipsis,
    Heart,
    Info,
    Pencil,
    Trophy,
    Volume2,
    VolumeX,
  } from '@lucide/svelte';
  import type { Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { canQueue } from '@/lib/playlists';
  import { session } from '@/lib/state/session.svelte';
  import AddToPlaylist from '@/lib/ui/AddToPlaylist.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { clock, noteName } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import Action from './Action.svelte';
  import Decide from './Decide.svelte';
  import KeyPick from './KeyPick.svelte';
  import { difficulty } from '@/lib/songs/level';
  import { motion } from '@/lib/ui/motion';
  import { mayInsert, why } from './extra';
  import WrongLyrics from '../song/WrongLyrics.svelte';
  import { previewer } from './preview.svelte';
  import { lib } from './library.svelte';

  let {
    song,
    key = $bindable(0),
    onadd,
    main = true,
    brief = false,
    title = $bindable(),
  }: {
    song: Song;
    key?: number;
    /** Score and key are already in the expanded row */
    brief?: boolean;
    onadd: (next?: boolean) => void;
    /** The main action goes here; on desktop it is at the bottom right */
    main?: boolean;
    title?: HTMLElement;
  } = $props();
  let more = $state(false),
    listing = $state(false),
    box = $state<HTMLElement>(),
    was = '';
  // On a song change the text slides in from the direction of the selection. Only the text moves;
  // the buttons stay put.
  $effect(() => {
    const id = song.id,
      e = box;
    if (!e || id === was) return;
    const first = !was;
    was = id;
    if (first || motion() === 'off') return;
    const y = motion() === 'full' ? lib.dir * 14 : 0;
    [...e.querySelectorAll('h1, .artist, .facts, .note, .range p')].forEach((x, i) =>
      x.animate(
        [
          { opacity: 0, translate: `0 ${y}px` },
          { opacity: 1, translate: '0 0' },
        ],
        { duration: 320, delay: i * 25, easing: 'cubic-bezier(.22, 1, .36, 1)', fill: 'backwards' },
      ),
    );
  });
  const mine = $derived(lib.stats?.range),
    fav = $derived(session.isFavorite(song.id));
  const LO = 40,
    HI = 84,
    pct = (m: number) => `${Math.max(0, Math.min(100, ((m - LO) / (HI - LO)) * 100))}%`;
  const diff = $derived(difficulty(song));
  const facts = $derived(
    [
      t(`common.lang.${song.lang}`),
      clock(song.duration_ms),
      song.bpm ? `${Math.round(song.bpm)} BPM` : '',
      diff && (main || diff.estimated)
        ? `${t('songs.difficulty')} ${diff.text}${diff.estimated ? `${t('common.sep.open')}${t('songs.estimated')}${t('common.sep.close')}` : ''}`
        : '',
      why(song)
        .map((k) => t(`songs.reason.${k}`))
        .join(t('common.sep.and')),
    ].filter(Boolean),
  );
</script>

<article bind:this={box} data-skin="song-info">
  <h1 bind:this={title}>{song.title}</h1>
  <p class={['artist', { none: !song.artist }]}>{song.artist || t('songs.no_artist')}</p>
  <p class="facts num">
    {#each facts as f (f)}<span>{f}</span>{/each}
  </p>
  {#if song.away}<p class="note">{t('songs.away')}</p>{:else if song.quality.needs_review}<p
      class="note"
    >
      {t('songs.needs_review')}
    </p>{:else if song.mode === 'simple'}<p class="note soft">
      {t('songs.simple')}
    </p>{:else if song.readiness.stems && !song.readiness.melody}<p class="note">
      {t('songs.no_melody')}
    </p>{/if}

  {#if !brief}<div class="score"><Decide {song} /></div>{/if}
  {#if song.range}
    <div class="range">
      <div class="track" aria-hidden="true">
        {#if mine}<i
            class="me"
            style:left={pct(mine.p10)}
            style:right="calc(100% - {pct(mine.p90)})"
          ></i>{/if}<i
          class="it"
          style:left={pct(song.range.p10 + key)}
          style:right="calc(100% - {pct(song.range.p90 + key)})"
        ></i>
      </div>
      <p>
        <span>
          <u class="it"></u>{t('songs.range')}
          {noteName(song.range.p10 + key)}–{noteName(song.range.p90 + key)}
        </span>{#if mine}<span>
            <u class="me"></u>{t('songs.your_range')}
            {noteName(mine.p10)}–{noteName(mine.p90)}
          </span>{/if}
      </p>
    </div>
  {/if}

  {#if !brief}<div class="key"><KeyPick {song} bind:key /></div>{/if}

  <div class="act">
    {#if main}<Action later={song.away} disabled={!canQueue(song)} onclick={() => onadd()} />{/if}
    {#if mayInsert()}<Button onclick={() => onadd(true)}>{t('songs.add_next')}</Button>{/if}
    {#if session.me}<IconButton
        label={fav ? t('songs.unfavorite') : t('songs.favorite')}
        pressed={fav}
        onclick={() => session.toggleFavorite(song.id)}
      >
        <Heart fill={fav ? 'currentColor' : 'none'} />
      </IconButton>{/if}
    <IconButton
      label={lib.preview ? t('songs.preview_on') : t('songs.preview_off')}
      pressed={lib.preview}
      onclick={() => {
        lib.togglePreview();
        if (!lib.preview) previewer.stop();
      }}
    >
      {#if lib.preview}<Volume2 />{:else}<VolumeX />{/if}
    </IconButton>
    <IconButton label={t('common.more')} onclick={() => (more = true)}><Ellipsis /></IconButton>
  </div>
</article>
<Sheet bind:open={more} title={song.title} center>
  <div class="menu">
    <Button
      variant="ghost"
      onclick={() => {
        more = false;
        listing = true;
      }}
    >
      <BookmarkPlus size={20} />{t('playlists.add_to')}
    </Button><Button variant="ghost" href="/songs/{song.id}">
      <Info size={20} />{t('songs.details')}
    </Button><Button variant="ghost" href="/songs/{song.id}/ranking">
      <Trophy size={20} />{t('songs.leaderboard')}
    </Button>{#if !session.isGuest && session.me && !song.away}<Button
        variant="ghost"
        href="/songs/{song.id}/edit"
      >
        <Pencil size={20} />{t('songs.edit')}
      </Button>{/if}{#if !song.away}<WrongLyrics
        {song}
        onpick={() => (more = false)}
      />{/if}{#if lib.preview}<div class="vol">
        <Slider
          label={t('songs.preview_volume')}
          value={previewer.volume}
          step={0.05}
          format={(v) => `${Math.round(v * 100)}%`}
          oninput={(v) => previewer.setVolume(v)}
        />
      </div>{/if}
  </div>
</Sheet>
<AddToPlaylist bind:open={listing} songs={[song]} key={key || null} />

<style>
  article {
    max-width: calc(620px * var(--scale));
    text-shadow: 0 1px 18px rgb(0 0 0 / 0.5);
  }
  h1 {
    font-size: clamp(30px, calc(4.4vw * var(--scale)), calc(68px * var(--scale)));
    line-height: 1.12;
    letter-spacing: -0.02em;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
    padding-bottom: 0.06em;
  }
  .artist {
    font-size: calc(22px * var(--scale));
    font-weight: 700;
    margin-top: 10px;
  }
  .facts {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 20px;
    margin-top: 12px;
    color: var(--ink-2);
  }
  .note {
    margin-top: 10px;
    color: var(--warn);
  }
  .soft {
    color: var(--ink);
  }
  .score {
    margin-top: 26px;
  }
  .range {
    margin-top: 24px;
    max-width: 440px;
  }
  .track {
    position: relative;
    height: 18px;
  }
  .track::before {
    content: '';
    position: absolute;
    inset: 8px 0 auto;
    height: 2px;
    background: var(--line);
  }
  i {
    position: absolute;
    border-radius: 3px;
    transition:
      left 0.25s var(--ease),
      right 0.25s var(--ease);
  }
  i.it {
    top: 4px;
    height: 4px;
    background: var(--ink);
  }
  i.me {
    top: 11px;
    height: 4px;
    background: var(--b);
  }
  .range p {
    display: flex;
    flex-wrap: wrap;
    gap: 2px 22px;
    font-size: var(--t-sm);
    margin-top: 6px;
  }
  .range span {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  u {
    width: 12px;
    height: 4px;
    border-radius: 2px;
  }
  u.it {
    background: var(--ink);
  }
  u.me {
    background: var(--b);
  }
  .key {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 16px;
    margin-top: 24px;
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    margin-top: 16px;
  }
  .menu {
    display: grid;
    justify-items: start;
  }
  .none {
    color: var(--ink-2);
    font-weight: 500;
  }
  .vol {
    width: 100%;
    min-width: 240px;
    padding: 14px 20px 0;
  }
  @media (max-width: 759px) {
    .act {
      gap: 6px;
    }
  }
  @media (max-height: 760px) {
    .score {
      margin-top: 16px;
    }
    .range,
    .key {
      margin-top: 14px;
    }
  }
  @media (min-width: 760px) and (max-height: 520px) {
    .score,
    .range,
    .facts {
      display: none;
    }
    h1 {
      font-size: 26px;
      -webkit-line-clamp: 1;
      line-clamp: 1;
    }
    .artist {
      font-size: var(--t);
      margin-top: 2px;
    }
    .facts {
      margin-top: 4px;
    }
    .key,
    .act {
      margin-top: 10px;
    }
  }
</style>
