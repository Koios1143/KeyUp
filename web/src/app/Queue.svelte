<script lang="ts">
  import {
    ArrowUpToLine,
    BookmarkPlus,
    Ellipsis,
    Lock,
    LockOpen,
    RotateCw,
    Shuffle,
    Trash2,
    Undo2,
    X,
  } from '@lucide/svelte';
  import { onMount, tick, untrack } from 'svelte';
  import { api, ApiFail } from '@/lib/api';
  import type { QueueItem } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { mine } from '@/lib/songs/best.svelte';
  import SongLine from '@/lib/songs/SongLine.svelte';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { clock, keyText } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import { spatial } from '@/lib/ui/spatial';
  import Sortable from '@/pages/remote/Sortable.svelte';
  import QueueOrder from '@/pages/settings/QueueOrder.svelte';
  import { hhmm, span } from './queue/format';
  import History from './queue/History.svelte';
  import Item from './queue/Item.svelte';
  import { levelOf } from '@/pages/remote/permissions';
  import { isMine, leftMs, schedule, singerNames, whyText } from './queue/queue';
  import { statusOf } from './queue/spots';
  import SaveForm from './queue/SaveForm.svelte';
  import StatusLine from './queue/StatusLine.svelte';
  import { queue } from './queue/state.svelte';
  import { picker } from './lyrics/picker.svelte';

  /**
   * `count`: show the song count itself when none is written outside; `item`: whose settings to
   * open at the start.
   */
  let { count = true, item: first = null }: { count?: boolean; item?: string | null } = $props();
  let menu = $state(false),
    root = $state<HTMLElement>(),
    tab = $state<'waiting' | 'history'>('waiting'),
    open = $state<string | null>(untrack(() => first)),
    ask = $state<'clear' | 'save' | null>(null),
    now = $state(Date.now()),
    left = $state(0);
  const list = $derived(room.queue),
    cur = $derived(room.room?.phase === 'result' ? null : room.current),
    can = $derived(queue.can),
    locked = $derived(room.room?.queue_locked ?? false);
  const plan = $derived(
      schedule(
        list,
        now,
        left,
        room.room?.party?.show_result_ms,
        (room.room?.party?.start_countdown_s ?? 4) * 1000,
      ),
    ),
    item = $derived(open ? list.find((q) => q.id === open) : undefined),
    at = $derived(item ? list.indexOf(item) : -1),
    undoable = $derived(
      !!room.room?.can_undo &&
        room.online &&
        ((!can.reorder && !can.clear) || (!can.view && queue.acted)),
    );
  const max = $derived(room.room?.party?.max_queue ?? null),
    full = $derived(max !== null && list.length >= max),
    total = $derived(
      max === null
        ? t('common.songs_count', { n: list.length })
        : t('order.count', { n: list.length, m: max }),
    );
  const clockTick = () => {
    now = Date.now();
    left = leftMs(room.room, room.position());
  };

  /** The rank is your own result, shown only on songs you sang. */
  const rankOf = (q: QueueItem) =>
    isMine(q, session.me?.profile.id) ? mine.rank(q.song.id) : null;
  onMount(() => {
    mine.want();
    clockTick();
    const id = setInterval(clockTick, 1000),
      off = queue.watch();
    return () => {
      clearInterval(id);
      off();
    };
  });
  $effect(() => {
    void [list, cur?.id, room.transport?.playing];
    clockTick();
  });
  // Return to the list when the song whose settings are open starts playing or is deleted.
  $effect(() => {
    if (open && !item) open = null;
  });

  /**
   * Who requested it, how long it is and settings that differ from usual. The start time is in the
   * song's settings.
   */
  const by = (q: QueueItem) => q.requested_by?.name ?? '',
    cast = (q: QueueItem) => {
      const n = singerNames(q);
      return n === by(q) ? '' : n;
    };
  const tags = (q: QueueItem) =>
    [
      by(q) ? t('queue.requested', { name: by(q) }) : '',
      q.song.duration_ms > 0 ? clock(q.song.duration_ms) : '',
      cast(q),
      q.relay ? t('queue.cast.relay') : '',
      q.key ? t('queue.key_tag', { k: keyText(q.key) }) : '',
      q.rate !== 1 ? t('queue.rate_tag', { n: Math.round(q.rate * 100) }) : '',
      q.scoring ? '' : t('queue.no_score_tag'),
    ].filter(Boolean);
  async function back() {
    const id = open;
    open = null;
    await tick();
    root?.querySelector<HTMLElement>(`[data-item="${id}"]`)?.focus();
  }
  function remove(q: QueueItem) {
    queue.remove(q.id);
    open = null;
    toast(t('queue.removed', { title: q.song.title }));
  }
  /** Only the owner can change settings. The server reorders immediately, and it can be undone. */
  async function order(fair_queue: boolean) {
    try {
      await api.patchSettings({ party: { fair_queue } });
      queue.acted = true;
      if (room.room?.party) room.room.party.fair_queue = fair_queue;
    } catch (e) {
      toast(t(`error.${e instanceof ApiFail ? e.code : 'internal'}`), 'bad');
    }
  }
  const move = spatial(() => root);
  function onkeydown(e: KeyboardEvent) {
    // Close the settings or confirmation inside the panel first, then the whole panel.
    if (
      e.key === 'Escape' &&
      (item || ask) &&
      document.querySelectorAll('dialog[open]').length <= 1
    ) {
      e.preventDefault();
      if (item) void back();
      else ask = null;
      return;
    }
    move(e);
  }
</script>

<svelte:window {onkeydown} />

<div class="queue" data-skin="queue" bind:this={root}>
  {#if item}
    <Item
      q={item}
      index={at}
      start={plan.starts[item.id]}
      onback={back}
      onremove={() => remove(item)}
    />
  {:else}
    <Segmented
      bind:value={tab}
      label={t('queue.tabs')}
      options={[
        { value: 'waiting', label: t('queue.waiting') },
        { value: 'history', label: t('queue.history') },
      ]}
      onchange={() => (ask = null)}
    />
    {#if tab === 'history'}<div class="hist"><History /></div>
    {:else}
      <div class="bar">
        <p class="num">
          {#if list.length}{#if count}<b>{total}</b>{/if}<small>
              {span(plan.total)}{t('common.sep.comma')}{t('queue.ends', { t: hhmm(plan.end) })}
            </small>{/if}
        </p>
        <IconButton label={t('queue.undo')} disabled={!undoable} onclick={() => queue.undo()}>
          <Undo2 size={21} />
        </IconButton>
        {#if !can.reorder}<IconButton
            label={t('queue.shuffle')}
            disabled={list.length < 2}
            onclick={() => room.send({ type: 'shuffle_queue' })}
          >
            <Shuffle size={21} />
          </IconButton>{/if}
        {#if !can.save || !can.lock || !can.clear || session.isOwner}<IconButton
            label={t('queue.more')}
            onclick={() => (menu = true)}
          >
            <Ellipsis size={21} />
          </IconButton>{/if}
      </div>
      {#if ask === 'clear' && list.length}
        <div class="ask" data-safe role="alertdialog" aria-label={t('queue.clear')}>
          <p><b>{t('queue.clear_q', { n: list.length })}</b><small>{t('queue.clear_h')}</small></p>
          <Button
            variant="danger"
            onclick={() => {
              queue.acted = true;
              room.send({ type: 'clear_queue' });
              ask = null;
            }}
          >
            {t('queue.clear')}
          </Button><Button variant="ghost" onclick={() => (ask = null)}>
            {t('common.cancel')}
          </Button>
        </div>
      {:else if ask === 'save'}<SaveForm history={false} onclose={() => (ask = null)} />{/if}
      {#if locked}<p class="note">
          <Lock size={18} /><span>
            <b>{t('queue.locked')}</b>{can.add
              ? t('queue.locked_guest')
              : t(
                  levelOf(room.room, 'can_lock') === 'owner'
                    ? 'queue.locked_owner'
                    : 'queue.locked_member',
                )}
          </span>{#if !can.lock}<Button
              variant="ghost"
              onclick={() => room.send({ type: 'lock_queue', on: false })}
            >
              {t('queue.unlock')}
            </Button>{/if}
        </p>{/if}
      {#if can.view}<p class="note">{whyText(can.view, room.room)}</p>{/if}

      {#if cur}<div class="now">
          <SongLine
            song={cur.song}
            rank={rankOf(cur)}
            length={false}
            note={[
              room.room?.phase === 'ready'
                ? t('queue.ready')
                : room.transport?.playing
                  ? t('queue.now')
                  : t('queue.paused'),
              singerNames(cur),
              t('queue.left', { t: clock(left) }),
            ]
              .filter(Boolean)
              .join(t('common.sep.comma'))}
          />
        </div>{/if}
      {#if list.length}
        <Sortable
          items={list}
          label={(q) => t('remote.move', { title: q.song.title })}
          canMove={() => !can.reorder && list.length > 1}
          onmove={(q, to) => queue.move(q.id, to)}
          canRemove={(q) => !can.remove(q)}
          onremove={remove}
        >
          {#snippet row(q, i)}{const job = $derived(queue.jobOf(q))}{const unsure = $derived(
              statusOf(q, job).kind === 'unsure',
            )}
            <button
              type="button"
              class="open"
              data-skin="queue-item"
              data-item={q.id}
              aria-label="{t('queue.open_item', { title: q.song.title })}{t(
                'common.sep.comma',
              )}{tags(q).join(t('common.sep.comma'))}"
              onclick={() => (open = q.id)}
            >
              <SongLine
                song={queue.songOf(q)}
                rank={rankOf(q)}
                size={56}
                note={tags(q).join(t('common.sep.comma'))}
                length={false}
                level={false}
              >
                <StatusLine {q} {job} />
              </SongLine>
            </button>
            {#if job?.state === 'failed' && q.job_id}<IconButton
                label={t('common.retry')}
                onclick={() => void queue.retry(job)}
              >
                <RotateCw size={20} />
              </IconButton>{:else if unsure && !can.view}<span class="pick">
                <Button onclick={() => picker.open(q.song)}>{t('order.lyrics.title')}</Button>
              </span>{/if}
            {#if !can.reorder && i > 0}<span class="wide">
                <IconButton
                  label="{t('queue.play_next')}{t('common.sep.colon')}{q.song.title}"
                  onclick={() => queue.move(q.id, 0)}
                >
                  <ArrowUpToLine size={20} />
                </IconButton>
              </span>{:else if !can.reorder && list.length > 1}<span class="wide hold"></span>{/if}
            {#if !can.remove(q)}<span class="wide">
                <IconButton
                  label="{t('queue.remove')}{t('common.sep.colon')}{q.song.title}"
                  onclick={() => remove(q)}
                >
                  <X size={20} />
                </IconButton>
              </span>{/if}
            <span class={['slim', { gone: unsure }]}>
              <IconButton
                label={t('queue.open_item', { title: q.song.title })}
                onclick={() => (open = q.id)}
              >
                <Ellipsis size={20} />
              </IconButton>
            </span>
          {/snippet}
        </Sortable>
      {:else}<div class="none">
          <b>{t('queue.empty')}</b>
          <p class="dim">{t('queue.empty_hint')}</p>
        </div>{/if}
      {#if !can.view && !can.add}<div class="dock">
          <p class="num">
            {queue.left === null
              ? ''
              : queue.left
                ? t('order.left', { n: queue.left })
                : full
                  ? t('order.full')
                  : t('order.left_none')}
          </p>
          <Button variant="primary" href="/">{t('songs.add')}</Button>
        </div>{/if}
    {/if}
  {/if}
</div>

<Sheet bind:open={menu} title={t('common.queue')} center>
  <div class="menu">
    {#if !can.save}<Button
        variant="ghost"
        disabled={!list.length}
        onclick={() => {
          menu = false;
          ask = 'save';
        }}
      >
        <BookmarkPlus size={20} />{t('queue.save_as')}
      </Button>{/if}
    {#if !can.lock}
      <Button
        variant="ghost"
        onclick={() => {
          menu = false;
          room.send({ type: 'lock_queue', on: !locked });
        }}
      >
        {#if locked}<LockOpen size={20} />{:else}<Lock size={20} />{/if}{t(
          locked ? 'queue.unlock' : 'queue.lock',
        )}
      </Button>
    {/if}
    {#if !can.clear}
      <Button
        variant="ghost"
        disabled={!list.length}
        onclick={() => {
          menu = false;
          ask = 'clear';
        }}
      >
        <Trash2 size={20} />{t('queue.clear')}
      </Button>
    {/if}
    {#if session.isOwner && room.room?.party}<div class="order">
        <b>{t('settings.items.fair_queue.l')}</b><QueueOrder
          fair={room.room.party.fair_queue}
          onchange={order}
        />
      </div>{/if}
  </div>
</Sheet>

<style>
  .menu {
    display: grid;
    justify-items: start;
    margin-left: -20px;
  }
  .order {
    display: grid;
    gap: 8px;
    margin: 12px 0 0 20px;
    padding-top: 16px;
    border-top: 1px solid var(--line);
    justify-self: stretch;
  }
  .queue {
    min-height: 40vh;
  }
  .hist {
    margin-top: 16px;
  }
  b {
    font-weight: 700;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .bar {
    display: flex;
    align-items: center;
    margin: 12px -10px 6px 0;
    min-height: var(--ctl);
  }
  .bar p {
    flex: 1;
  }
  .bar b,
  .bar small {
    display: block;
    line-height: 1.4;
  }
  .bar b {
    font-size: var(--t-sm);
  }
  .ask {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    padding: 12px 0;
  }
  .ask p {
    flex: 1 1 200px;
  }
  .ask small {
    display: block;
  }
  .note {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 0;
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  .note span {
    flex: 1;
  }
  .note b {
    display: block;
    color: var(--ink);
  }
  .note :global(svg) {
    flex: none;
  }
  .now {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 0 14px;
    margin-bottom: 6px;
    border-bottom: 1px solid var(--line);
  }
  .open {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 12px;
    text-align: left;
    min-height: 52px;
  }
  .open:hover :global(.txt > b) {
    text-decoration: underline;
    text-underline-offset: 4px;
    text-decoration-thickness: 1px;
  }

  .hold {
    flex: none;
    width: var(--ctl);
  }
  .queue :global(.in) {
    gap: 6px;
  }
  .queue :global(.grip) {
    margin-right: 2px;
  }
  .pick :global(.b) {
    color: var(--warn);
    background: color-mix(in srgb, var(--warn) 16%, transparent);
    padding: 0 16px;
  }
  .dock {
    position: sticky;
    z-index: 3;
    bottom: var(--dock, -24px);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    margin: 14px calc(var(--dock-out, 24px) * -1) 0;
    padding: 12px var(--dock-out, 24px);
    background: var(--dock-bg, #111114);
    box-shadow: var(--dock-under, none);
    border-top: 1px solid var(--line);
  }
  .dock p {
    font-weight: 700;
  }
  .none {
    display: grid;
    justify-items: center;
    gap: 4px;
    padding: 48px 0;
    text-align: center;
  }
  .none :global(.b) {
    margin-top: 14px;
  }
  @media (max-width: 759px) {
    .wide,
    .gone {
      display: none;
    }
    .queue {
      min-height: 62dvh;
    }
  }
</style>
