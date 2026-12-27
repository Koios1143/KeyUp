<script lang="ts">
  import { BookmarkPlus, RotateCcw } from '@lucide/svelte';
  import type { HistoryItem } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { mine } from '@/lib/songs/best.svelte';
  import SongLine from '@/lib/songs/SongLine.svelte';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { keyText } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import { hhmm } from './format';
  import { askAdd } from './ask.svelte';
  import { againKey, isMine, singerNames, whyText } from './queue';
  import SaveForm from './SaveForm.svelte';
  import { queue } from './state.svelte';

  let saving = $state(false);
  const list = $derived(room.room?.history ?? []),
    can = $derived(queue.can);
  const note = (h: HistoryItem) =>
    [
      t('queue.sung_at', { t: hhmm(h.finished_at) }),
      singerNames(h.item),
      h.item.key ? t('queue.key_tag', { k: keyText(h.item.key) }) : '',
      h.skipped ? t('queue.skipped') : '',
    ]
      .filter(Boolean)
      .join(t('common.sep.comma'));
  const again = (h: HistoryItem) => {
    const key = againKey(h, session.me?.profile.id);
    askAdd.want(h.item.song, { key }, (who) => room.enqueue(h.item.song, { key, ...who }));
  };
</script>

{#if list.length}
  {#if saving}<SaveForm history onclose={() => (saving = false)} />
  {:else}<div class="bar">
      <Button disabled={!!can.save} onclick={() => (saving = true)}>
        <BookmarkPlus size={20} />{t('queue.save_as')}
      </Button>{#if can.save}<small>{whyText(can.save, room.room)}</small>{/if}
    </div>{/if}
  {#if can.add}<p class="why">{whyText(can.add, room.room)}</p>{/if}
  <ol>
    {#each list as h (h.item.id)}
      <li class={{ cutoff: h.skipped }}>
        <SongLine
          song={h.item.song}
          rank={isMine(h.item, session.me?.profile.id) ? mine.rank(h.item.song.id) : null}
          note={note(h)}
          length={false}
        />
        <IconButton
          label="{t('queue.again')}{t('common.sep.colon')}{h.item.song.title}"
          disabled={!!can.add}
          onclick={() => again(h)}
        >
          <RotateCcw size={20} />
        </IconButton>
      </li>
    {/each}
  </ol>
{:else}<div class="none">
    <b>{t('queue.no_history')}</b>
    <p class="dim">{t('queue.no_history_hint')}</p>
  </div>{/if}

<style>
  .bar {
    display: flex;
    align-items: center;
    gap: 14px;
    margin-bottom: 10px;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .why {
    color: var(--warn);
    font-size: var(--t-sm);
    margin-bottom: 8px;
  }
  li {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 0;
  }
  .cutoff :global(.txt > b) {
    color: var(--ink-2);
  }
  .none {
    padding: 48px 0;
    text-align: center;
  }
  .none p {
    margin-top: 4px;
  }
</style>
