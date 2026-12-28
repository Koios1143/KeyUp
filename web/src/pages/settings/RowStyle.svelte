<!-- Choose the song row style. Every option is a real song row, using songs from the library. -->
<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { prefs } from '@/lib/state/prefs.svelte';
  import { LOOKS } from '../songs/look';
  import SongRow from '../songs/Row.svelte';
  import { label } from './sections';
  let song = $state.raw<Song | null>(null),
    w = $state(0),
    rem = $state(1);
  const H = 76,
    near = 0,
    place = $derived({ x: 0, y: (H * rem) / 2, h: H * rem, near, far: 0 });
  onMount(() => {
    rem = parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--scale')) || 1;
    api.songs({ limit: 24 }).then(
      (r) => {
        song =
          r.items.find((s) => s.cover && s.difficulty) ??
          r.items.find((s) => s.difficulty) ??
          r.items[0] ??
          null;
      },
      () => {},
    );
  });
</script>

<div class="g" role="radiogroup" aria-label={label('song_row')}>
  {#each LOOKS as v, i (v)}
    <label class={{ on: prefs.ui.theme.song_row === v }}>
      <input
        class="sr"
        type="radio"
        name="song_row"
        checked={prefs.ui.theme.song_row === v}
        onchange={() => {
          prefs.ui.theme.song_row = v;
          prefs.save();
        }}
      />
      {#if song}<ul
          class="p"
          aria-hidden="true"
          style:height="{H * rem}px"
          bind:clientWidth={
            () => w,
            (x) => {
              if (!i) w = x;
            }
          }
        >
          <SongRow
            {song}
            look={v}
            sample
            on={false}
            open={false}
            narrow={w / rem < 480}
            {place}
            {rem}
            at={undefined}
            today={0}
          />
        </ul>{/if}
      <span>{t(`settings.look.song_row.${v}`)}</span>
    </label>
  {/each}
</div>

<style>
  .g {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 400px), 1fr));
    gap: 8px;
    margin: 0 -10px;
  }
  label {
    display: grid;
    gap: 10px;
    padding: 10px;
    border-radius: 14px;
    cursor: pointer;
    font-size: var(--t-sm);
    font-weight: 700;
    color: var(--ink-2);
  }
  label:hover {
    background: var(--fill);
  }
  .on {
    background: var(--fill-2);
    color: var(--ink);
  }
  label:has(:focus-visible) {
    outline: 2px solid #fff;
  }
  .p {
    position: relative;
    overflow: hidden;
    pointer-events: none;
  }
  .p :global(li) {
    left: 0;
    animation: none;
  }
</style>
