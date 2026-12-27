<script lang="ts">
  import { Headphones, Trash2 } from '@lucide/svelte';
  import type { Performance } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import SongLine from '@/lib/songs/SongLine.svelte';
  import { mayHear } from '@/lib/take/hear';
  import { ago, keyText } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Rank from '@/lib/ui/Rank.svelte';
  import { go } from '@/app/router.svelte';
  import { songOf } from './songs.svelte';
  /** `ondelete`: present only when this entry can be deleted. */
  let { p, ondelete }: { p: Performance; ondelete?: () => void } = $props();
  const song = $derived(songOf(p.song_id));
</script>

<li>
  <a href="/results/{p.id}">
    {#if song}<SongLine
        {song}
        size={52}
        rank={p.score?.rank ?? null}
        note={p.song_artist}
        length={false}
      />{:else}<span class="none" aria-hidden="true">{[...p.song_title][0]}</span><span class="t">
        <b class="cut">{p.song_title}</b><small class="cut">
          {#if p.score}<Rank rank={p.score.rank} size={15} />　{/if}{p.song_artist}
        </small>
      </span>{/if}
    <span class="s num">
      {#if p.score}<b>{p.score.total.toFixed(2)}</b>{:else}<span class="dim">
          {t('profile.page.no_score')}
        </span>{/if}<small>
        {ago(p.sung_at)}{p.key ? `　${t('queue.key_tag', { k: keyText(p.key) })}` : ''}
      </small>
    </span>
  </a>{#if mayHear(p)}<IconButton
      label="{t('take.listen')}{t('common.sep.colon')}{p.song_title}"
      onclick={() => go(`/results/${p.id}?listen`)}
    >
      <Headphones size={18} />
    </IconButton>{/if}{#if ondelete}<IconButton
      label="{t('profile.result.remove')}{t('common.sep.colon')}{p.song_title}"
      onclick={ondelete}
    >
      <Trash2 size={18} />
    </IconButton>{/if}
</li>

<style>
  li {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  a {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 8px 10px;
    margin: 0 0 0 -10px;
    border-radius: 10px;
    transition: background 0.15s;
  }
  a:hover {
    background: var(--fill);
  }
  .none {
    display: grid;
    place-items: center;
    width: 52px;
    height: 52px;
    flex: none;
    border-radius: var(--radius);
    background: var(--fill-2);
    font-weight: 900;
    font-size: 20px;
    color: var(--ink-3);
  }
  .t {
    flex: 1;
    min-width: 0;
  }
  b,
  small {
    display: block;
    font-weight: 700;
  }
  small {
    font-size: var(--t-xs);
    font-weight: 400;
    color: var(--ink-2);
  }
  .s {
    flex: none;
    min-width: 9em;
    text-align: right;
    white-space: nowrap;
  }
  /* On phones the width goes to the song title; what matters here is the score. */
  @media (max-width: 759px) {
    .s {
      min-width: 0;
    }
    a :global(.lv) {
      display: none;
    }
  }
</style>
