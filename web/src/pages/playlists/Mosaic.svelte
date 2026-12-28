<script lang="ts">
  import { ListMusic } from '@lucide/svelte';
  import { fileUrl, type PlaylistCover } from '@/lib/api';
  /** Playlist cover: a 2x2 grid with four or more songs, otherwise just the first song. */
  let { covers }: { covers: PlaylistCover[] } = $props();
  const shown = $derived(covers.length >= 4 ? covers.slice(0, 4) : covers.slice(0, 1));
  let bad = $state.raw<Set<string>>(new Set());
</script>

<span class={{ four: shown.length === 4 }} aria-hidden="true">
  {#each shown as c (c.song_id)}<i style:background-color={c.color ?? '#2a2a30'}>
      {#if c.path && !bad.has(c.song_id)}<img
          src={fileUrl(c.song_id, c.path)}
          alt=""
          loading="lazy"
          decoding="async"
          onerror={() => (bad = new Set([...bad, c.song_id]))}
        />{/if}
    </i>{:else}<i class="none"><ListMusic /></i>{/each}
</span>

<style>
  span {
    display: grid;
    aspect-ratio: 1;
    width: 100%;
    border-radius: var(--radius);
    overflow: hidden;
  }
  .four {
    grid-template: 1fr 1fr / 1fr 1fr;
  }
  i {
    display: grid;
    place-items: center;
    overflow: hidden;
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .none {
    background: var(--fill-2);
    color: var(--ink-3);
  }
  .none :global(svg) {
    width: 34%;
    height: 34%;
  }
</style>
