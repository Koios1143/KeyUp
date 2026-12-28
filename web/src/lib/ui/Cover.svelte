<script lang="ts">
  import { fileUrl, type Song } from '@/lib/api';
  let { song, size, wide = false }: { song: Song; size?: number; wide?: boolean } = $props();
  let bad = $state(false);
  const src = $derived(song.cover ? fileUrl(song.id, song.cover.path) : null);
  $effect(() => {
    void src;
    bad = false;
  });
</script>

<span
  class={{ wide }}
  style:width={size ? `${wide ? (size * 16) / 9 : size}px` : '100%'}
  style:background={song.color ?? '#2a2a30'}
>
  {#if src && !bad}<img
      {src}
      alt=""
      referrerpolicy="no-referrer"
      loading="lazy"
      decoding="async"
      onerror={() => (bad = true)}
    />{:else}<b aria-hidden="true">{song.title.match(/[\p{L}\p{N}]/u)?.[0] ?? ''}</b>{/if}
</span>

<style>
  span {
    display: grid;
    place-items: center;
    aspect-ratio: 1;
    border-radius: var(--radius);
    overflow: hidden;
    flex: none;
    container-type: inline-size;
  }
  .wide {
    aspect-ratio: 16 / 9;
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  b {
    font-weight: 900;
    font-size: 40cqi;
    color: rgb(0 0 0 / 0.55);
  }
</style>
