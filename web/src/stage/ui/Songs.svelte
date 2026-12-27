<script lang="ts">
  import { Search } from '@lucide/svelte';
  import { api, type Song } from '@/lib/api';
  import QueueList from '@/app/Queue.svelte';
  import { queue } from '@/app/queue/state.svelte';
  import { spotIn } from '@/app/queue/spots';
  import AddPill from '@/pages/songs/AddPill.svelte';
  import { askAdd } from '@/app/queue/ask.svelte';
  import { whyText } from '@/app/queue/queue';
  import { t } from '@/lib/i18n';
  import { canQueue } from '@/lib/playlists';
  import { room } from '@/lib/state/room.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Cover from '@/lib/ui/Cover.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  /**
   * Choose the next song and adjust the queue while singing. Does not leave the stage, and the
   * playing song is unaffected.
   */
  let { open = $bindable(false) }: { open?: boolean } = $props();
  let tab = $state<'pick' | 'queue'>('pick'),
    q = $state(''),
    items = $state.raw<Song[]>([]),
    next = $state<string | null>(null),
    busy = $state(false),
    failed = $state(false),
    run = 0;
  const why = $derived(queue.can.add);
  async function load(more = false) {
    const id = ++run;
    busy = true;
    failed = false;
    try {
      const r = await api.songs({
        q: q.trim() || undefined,
        sort: 'recent',
        limit: 40,
        cursor: more ? next : null,
      });
      if (id !== run) return;
      items = more
        ? [...items, ...r.items.filter((x) => !items.some((y) => y.id === x.id))]
        : r.items;
      next = r.next_cursor ?? null;
    } catch {
      if (id === run) failed = true;
    } finally {
      if (id === run) busy = false;
    }
  }
  $effect(() => {
    if (!open || tab !== 'pick') return;
    void q;
    const id = setTimeout(() => void load(), q ? 220 : 0);
    return () => clearTimeout(id);
  });
  /**
   * "Go to song" links in the list are changed to switch to song selection without leaving the
   * stage.
   */
  const stay = (e: MouseEvent) => {
    if ((e.target as Element).closest('a[href="/"]')) {
      e.preventDefault();
      tab = 'pick';
    }
  };
</script>

<Sheet bind:open title={t('stage.idle.choose')}>
  <Segmented
    bind:value={tab}
    label={t('stage.idle.choose')}
    options={[
      { value: 'pick', label: t('common.songs') },
      {
        value: 'queue',
        label: room.queue.length ? `${t('common.queue')} ${room.queue.length}` : t('common.queue'),
      },
    ]}
  />
  {#if tab === 'queue'}<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="q" onclickcapture={stay}><QueueList /></div>
  {:else}
    <label class="find">
      <Search size={20} aria-hidden="true" /><input
        type="search"
        bind:value={q}
        placeholder={t('songs.search_hint')}
        aria-label={t('songs.search')}
        autocomplete="off"
      />
    </label>
    {#if why}<p class="dim">{whyText(why, room.room)}</p>{/if}
    <ul aria-busy={busy}>
      {#each items as s (s.id)}
        <li>
          <Cover song={s} size={52} /><span class="txt">
            <b class="cut">{s.title}</b><small class="cut">{s.artist}</small>
          </span><AddPill
            title={s.title}
            spot={spotIn(room.room, (x) => x.song.id === s.id)}
            disabled={!canQueue(s) || !!why}
            onadd={() => askAdd.want(s, {}, (who) => room.enqueue(s, who))}
            onspot={() => (tab = 'queue')}
          />
        </li>
      {/each}
    </ul>
    {#if failed}<div class="none">
        <p>{t('songs.load_failed')}</p>
        <Button onclick={() => void load()}>{t('common.retry')}</Button>
      </div>
    {:else if !items.length && !busy}<p class="none dim">
        {q ? t('songs.no_match', { q: q.trim() }) : t('songs.empty')}
      </p>
    {:else if next}<div class="none">
        <Button {busy} onclick={() => void load(true)}>{t('common.more')}</Button>
      </div>{/if}
  {/if}
</Sheet>

<style>
  .find {
    display: flex;
    align-items: center;
    gap: 12px;
    margin: 14px 0 8px;
    padding: 0 16px;
    min-height: var(--ctl);
    border-radius: var(--radius);
    background: var(--fill);
  }
  .find:focus-within {
    background: var(--fill-2);
  }
  input {
    flex: 1;
    min-width: 0;
    height: var(--ctl);
    background: none;
    border: 0;
    outline: 0;
    font-size: var(--t);
  }
  .q {
    margin-top: 12px;
  }
  ul {
    display: grid;
  }
  li {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 7px 0;
  }
  .txt {
    flex: 1;
    min-width: 0;
  }
  b,
  small {
    display: block;
  }
  b {
    font-weight: 700;
  }
  small {
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  .none {
    display: grid;
    justify-items: center;
    gap: 12px;
    padding: 24px 0;
    text-align: center;
  }
</style>
