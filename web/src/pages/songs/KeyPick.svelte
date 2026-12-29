<!-- Key, the key used last time, and a suggestion based on vocal range. -->
<script lang="ts">
  import { tick } from 'svelte';
  import type { Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { mine } from '@/lib/songs/best.svelte';
  import LastKey from '@/lib/songs/LastKey.svelte';
  import { suggestKey } from '@/lib/state/keyfit';
  import Button from '@/lib/ui/Button.svelte';
  import { keyText } from '@/lib/ui/format';
  import Stepper from '@/lib/ui/Stepper.svelte';
  import { lib } from './library.svelte';
  let {
    song,
    key = $bindable(),
    room,
  }: {
    song: Song;
    key: number;
    /** Available width. When given, everything stays on one line and the last key gives way. */
    room?: number;
  } = $props();
  let box = $state<HTMLElement>(),
    tight = $state(false);
  const fit = $derived(suggestKey(song.range, lib.stats?.range));
  $effect(() => {
    void [song.id, fit, mine.key.get(song.id)];
    if (room === undefined) return;
    tight = false;
    void tick().then(() => {
      if (box) tight = box.offsetHeight > box.children[0].clientHeight * 1.5;
    });
  });
</script>

<div bind:this={box}>
  <Stepper
    bind:value={key}
    min={-6}
    max={6}
    label={t('common.key')}
    format={keyText}
  />{#if !tight}<LastKey last={mine.key.get(song.id)} bind:key />{/if}{#if fit === null}<span
      class="dim"
    >
      {t('songs.key_unknown')}
    </span>{:else if fit === 0}<span class="dim">
      {t('songs.key_ok')}
    </span>{:else}<Button pressed={key === fit} onclick={() => (key = key === fit ? 0 : fit!)}>
      {t('songs.key_fit', { key: keyText(fit) })}
    </Button>{/if}
</div>

<style>
  div {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 12px;
  }
  span {
    font-size: var(--t-sm);
    white-space: nowrap;
  }
  @media (min-width: 760px) and (max-height: 520px) {
    div > :global(:not([role='group'])) {
      display: none;
    }
  }
</style>
