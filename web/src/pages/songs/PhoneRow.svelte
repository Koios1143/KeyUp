<!--
  One row of the phone list: cover, title, artist and length. Pressing here shows song information;
  the request button is on the right.
-->
<script lang="ts">
  import { Check } from '@lucide/svelte';
  import StatusLine from '@/app/queue/StatusLine.svelte';
  import type { Song } from '@/lib/api';
  import SongLine from '@/lib/songs/SongLine.svelte';
  import { t } from '@/lib/i18n';
  import { lib } from './library.svelte';
  import { listFacts, siteName, siteOf } from '../import/servers.svelte';
  import { hitOf, online } from './online.svelte';
  let { song: s, onclick }: { song: Song; onclick: () => void } = $props();
  const yes = $derived(lib.picked.has(s.id)),
    web = $derived(hitOf(s)),
    spot = $derived(web && online.spot(web)),
    long = $derived(web && online.why(web));
</script>

{#snippet over()}{#if lib.picking}<span class={['ck', { yes }]}>
      {#if yes}<Check size={16} strokeWidth={3} />{/if}
    </span>{/if}{/snippet}
<button aria-pressed={lib.picking ? yes : undefined} {onclick}>
  {#if web}<SongLine
      song={s}
      size={56}
      rank={null}
      level={false}
      wrap
      length={!!s.duration_ms}
      note={spot?.at
        ? null
        : [web.song_id ? t('import.in_library') : siteName(siteOf(web)), ...listFacts(web), long]
            .filter(Boolean)
            .join(t('common.sep.comma'))}
    >
      {#if spot?.at}<StatusLine q={spot.item} job={online.jobFor(spot)} />{/if}
    </SongLine>{:else}<SongLine song={s} size={56} level="inline" {over} />{/if}
</button>

<style>
  button {
    flex: 1;
    min-width: 0;
    display: flex;
    padding: 8px 0;
    user-select: none;
    -webkit-user-select: none;
    -webkit-touch-callout: none;
  }
  .ck {
    position: absolute;
    left: 4px;
    top: 4px;
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border-radius: 50%;
    border: 2px solid #fff;
    background: rgb(7 7 9 / 0.7);
  }
  .ck.yes {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--on-accent);
  }
</style>
