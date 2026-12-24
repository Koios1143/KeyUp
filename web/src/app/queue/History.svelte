<script lang="ts">
  import { BookmarkPlus, RotateCcw } from '@lucide/svelte';
  import type { HistoryItem } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Cover from '@/lib/ui/Cover.svelte';
  import { keyText } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import { hhmm } from './format';
  import { againKey, singerNames, whyText } from './queue';
  import SaveForm from './SaveForm.svelte';
  import { queue } from './state.svelte';

  let saving = $state(false);
  const list = $derived(room.room?.history ?? []), can = $derived(queue.can);
  const again = (h: HistoryItem) => room.enqueue(h.item.song, { key: againKey(h, session.me?.profile.id) });
</script>

{#if list.length}
  {#if saving}<SaveForm history onclose={() => (saving = false)} />
  {:else}<div class="bar"><Button disabled={!!can.save} onclick={() => (saving = true)}><BookmarkPlus size={20} />{t('queue.save_as')}</Button>{#if can.save}<small>{whyText(can.save, room.room)}</small>{/if}</div>{/if}
  {#if can.add}<p class="why">{whyText(can.add, room.room)}</p>{/if}
  <ol>
    {#each list as h (h.item.id)}
      <li class={{ cutoff: h.skipped }}><Cover song={h.item.song} size={48} />
        <div><b class="cut">{h.item.song.title}</b><small class="cut num">{[t('queue.sung_at', { t: hhmm(h.finished_at) }), singerNames(h.item), h.item.key ? t('queue.key_tag', { k: keyText(h.item.key) }) : '', h.skipped ? t('queue.skipped') : ''].filter(Boolean).join('，')}</small></div>
        <IconButton label="{t('queue.again')}：{h.item.song.title}" disabled={!!can.add} onclick={() => again(h)}><RotateCcw size={20} /></IconButton></li>
    {/each}
  </ol>
{:else}<div class="none"><b>{t('queue.no_history')}</b><p class="dim">{t('queue.no_history_hint')}</p></div>{/if}

<style>
  .bar { display: flex; align-items: center; gap: 14px; margin-bottom: 10px; } small { font-size: var(--t-xs); color: var(--ink-2); } .why { color: var(--warn); font-size: var(--t-sm); margin-bottom: 8px; }
  li { display: flex; align-items: center; gap: 12px; padding: 8px 0; } li div { flex: 1; } li b, li small { display: block; } .cutoff b { color: var(--ink-2); } .none { padding: 48px 0; text-align: center; } .none p { margin-top: 4px; }
</style>
