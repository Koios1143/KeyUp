<!-- Key, the key used last time, and a suggestion based on vocal range. -->
<script lang="ts">
  import type { Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { mine } from '@/lib/songs/best.svelte';
  import LastKey from '@/lib/songs/LastKey.svelte';
  import { suggestKey } from '@/lib/state/keyfit';
  import Button from '@/lib/ui/Button.svelte';
  import { keyText } from '@/lib/ui/format';
  import Stepper from '@/lib/ui/Stepper.svelte';
  import { lib } from './library.svelte';
  let { song, key = $bindable() }: { song: Song; key: number } = $props();
  const fit = $derived(suggestKey(song.range, lib.stats?.range));
</script>

<div>
  <Stepper bind:value={key} min={-6} max={6} label={t('common.key')} format={keyText} /><LastKey
    last={mine.key.get(song.id)}
    bind:key
  />{#if fit === null}<span class="dim">{t('songs.key_unknown')}</span>{:else if fit === 0}<span
      class="dim"
    >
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
