<script lang="ts">
  import {
    ArrowLeft,
    BookmarkPlus,
    Check,
    Ellipsis,
    ListPlus,
    Pencil,
    Plus,
    Shuffle,
    Trash2,
    Upload,
  } from '@lucide/svelte';
  import { onMount } from 'svelte';
  import { jobText, span } from '@/app/queue/format';
  import { queue } from '@/app/queue/state.svelte';
  import { askAdd, type Who } from '@/app/queue/ask.svelte';
  import { listen } from '@/app/queue/sound.svelte';
  import { whyText } from '@/app/queue/queue';
  import { go } from '@/app/router.svelte';
  import {
    api,
    ApiFail,
    fileUrl,
    type ErrorCode,
    type Playlist,
    type PlaylistItem,
    type Song,
  } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import {
    canEdit,
    canManage,
    coversOf,
    duplicates,
    isReady,
    moved,
    putBack,
    visibility,
  } from '@/lib/playlists';
  import { mine } from '@/lib/songs/best.svelte';
  import SongLine from '@/lib/songs/SongLine.svelte';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { socket } from '@/lib/state/socket';
  import { toast } from '@/lib/state/toast.svelte';
  import AddToPlaylist from '@/lib/ui/AddToPlaylist.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Empty from '@/lib/ui/Empty.svelte';
  import { keyText } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { spatial } from '@/lib/ui/spatial';
  import Sortable from '../remote/Sortable.svelte';
  import AddSongs from './AddSongs.svelte';
  import Export from './Export.svelte';
  import ItemMenu from './ItemMenu.svelte';
  import ListForm from './ListForm.svelte';
  import Mosaic from './Mosaic.svelte';

  let { params }: { params: Record<string, string> } = $props();
  let list = $state.raw<Playlist | null>(null),
    error = $state<ErrorCode | null>(null),
    root = $state<HTMLElement>(),
    busy = $state(false);
  let editing = $state(false),
    adding = $state(false),
    exporting = $state(false),
    deleting = $state(false),
    other = $state(false),
    menu = $state<string | null>(null),
    picking = $state(false),
    sel = $state.raw<Set<string>>(new Set());
  /** The items to add to another playlist or export. Null means the whole list. */
  let target = $state.raw<PlaylistItem[]>([]);
  const me = $derived(session.me?.profile),
    member = $derived(!!me && me.role !== 'guest'),
    items = $derived(list?.items ?? []),
    edit = $derived(!!list && canEdit(list, me)),
    manage = $derived(!!list && canManage(list, me));
  const ready = $derived(items.filter(isReady)),
    dups = $derived(duplicates(items)),
    chosen = $derived(items.filter((i) => sel.has(i.id))),
    total = $derived(items.reduce((n, i) => n + (i.song?.duration_ms ?? 0), 0)),
    can = $derived(queue.can),
    covers = $derived(list ? coversOf(list) : []),
    item = $derived(menu ? (items.find((i) => i.id === menu) ?? null) : null);
  const mayNext = $derived(!can.add && !can.insert);

  const fail = (e: unknown) =>
    toast(t(`error.${e instanceof ApiFail ? e.code : 'internal'}`), 'bad');
  let run = 0;
  async function load(id = params.id, quiet = false) {
    const n = ++run;
    try {
      const l = await api.playlist(id);
      if (n !== run || params.id !== id) return;
      list = l;
      error = null;
      sel = new Set([...sel].filter((x) => l.items.some((i) => i.id === x)));
    } catch (e) {
      if (n === run && (!quiet || (e instanceof ApiFail && e.code === 'not_found'))) {
        error = e instanceof ApiFail ? e.code : 'internal';
        list = null;
      }
    }
  }
  $effect(() => {
    const id = params.id;
    list = null;
    error = null;
    picking = false;
    sel = new Set();
    void load(id);
  });
  onMount(() => {
    mine.want();
    let timer: ReturnType<typeof setTimeout>;
    const later = () => {
      clearTimeout(timer);
      timer = setTimeout(() => load(params.id, true), 300);
    };
    const a = socket.on('playlist_changed', (m) => {
        if (m.playlist_id === params.id) later();
      }),
      b = socket.on('job', ({ job }) => {
        if (list?.items.some((i) => i.job?.id === job.id))
          list = {
            ...list,
            items: list.items.map((i) => (i.job?.id === job.id ? { ...i, job } : i)),
          };
      });
    return () => {
      a();
      b();
      clearTimeout(timer);
    };
  });

  /** Update the screen first, then send; reload on failure. */
  async function change(next: PlaylistItem[], send: () => Promise<unknown>) {
    if (!list) return false;
    list = { ...list, items: next };
    try {
      await send();
      return true;
    } catch (e) {
      fail(e);
      void load(params.id, true);
      return false;
    }
  }
  const order = (i: PlaylistItem, to: number) => {
    const next = moved(items, i.id, to);
    void change(next, () =>
      api.orderPlaylist(
        params.id,
        next.map((x) => x.id),
      ),
    );
  };
  const setKey = (key: number | null) => {
    const i = item;
    if (i)
      void change(
        items.map((x) => (x.id === i.id ? { ...x, key } : x)),
        () => api.patchPlaylistItem(params.id, i.id, { key }),
      );
  };
  async function remove(which: PlaylistItem[]) {
    const id = params.id,
      before = items,
      ids = new Set(which.map((i) => i.id));
    if (!which.length) return;
    const ok = await change(
      before.filter((i) => !ids.has(i.id)),
      async () => {
        for (const i of which) await api.removePlaylistItem(id, i.id);
      },
    );
    if (!ok) return;
    if (picking) {
      picking = false;
      sel = new Set();
    }
    let undone = false;
    const songs = which.filter((i) => i.song),
      one = which.length === 1 ? (which[0].song?.title ?? which[0].job?.title ?? '') : null;
    toast(
      one !== null
        ? t('playlists.removed', { title: one })
        : t('playlists.removed_n', { n: which.length }),
      'info',
      songs.length
        ? {
            label: t('playlists.undo'),
            run: () => {
              if (!undone) void restore(id, songs, before);
              undone = true;
            },
          }
        : undefined,
    );
  }
  /**
   * Adds them again and puts them back in place. The added-by user and time will be the current
   * ones.
   */
  async function restore(id: string, which: PlaylistItem[], before: PlaylistItem[]) {
    try {
      let l: Playlist | null = null;
      for (const i of which) {
        l = await api.addToPlaylist(id, i.song!.id, i.key);
        const last = l.items.at(-1);
        if (last)
          l = await api.orderPlaylist(
            id,
            putBack(
              l.items,
              last.id,
              before.findIndex((x) => x.id === i.id),
            ),
          );
      }
      if (l && params.id === id) list = l;
    } catch (e) {
      fail(e);
      void load(params.id, true);
    }
  }

  const blocked = () => {
    if (can.add) toast(whyText(can.add, room.room), 'bad');
    return !!can.add;
  };
  async function enqueue(which: PlaylistItem[], next = false, who?: Who) {
    const l = which.filter(isReady);
    if (!l.length) {
      toast(t('playlists.nothing_ready'), 'bad');
      return;
    }
    if (blocked()) return;
    busy = true;
    // "Play next" always goes to the very front, so send in reverse to keep the order.
    await queue.addMany(l.length, () => {
      for (const i of next ? l.toReversed() : l)
        room.send({
          type: 'enqueue',
          song_id: i.song!.id,
          key: who?.key ?? i.key ?? null,
          next,
          singers: who?.singers ?? [],
          relay: who?.relay ?? null,
        });
    });
    busy = false;
    if (picking) {
      picking = false;
      sel = new Set();
    }
  }
  const one = (i: PlaylistItem, next = false) => {
    if (i.song) askAdd.want(i.song, { next, key: i.key }, (who) => void enqueue([i], next, who));
  };
  const playAll = (shuffle: boolean) => {
    if (list) listen.gate({ playlist: { id: list.id, shuffle } }, () => void enqueueAll(shuffle));
  };
  async function enqueueAll(shuffle: boolean) {
    if (!list || blocked()) return;
    busy = true;
    const id = list.id;
    await queue.addMany(ready.length, () =>
      room.send({ type: 'enqueue_playlist', playlist_id: id, shuffle }),
    );
    busy = false;
  }
  async function del() {
    if (!list) return;
    busy = true;
    try {
      await api.deletePlaylist(list.id);
      toast(t('playlists.deleted', { name: list.name }));
      go('/playlists', true);
    } catch (e) {
      fail(e);
    }
    busy = false;
  }

  function toggle(id: string) {
    const s = new Set(sel);
    if (!s.delete(id)) s.add(id);
    sel = s;
  }
  const songsOf = (l: PlaylistItem[]): Song[] => l.flatMap((i) => (i.song ? [i.song] : []));
  const line = (s: Song, i: PlaylistItem) =>
    [
      s.artist || t('songs.no_artist'),
      i.key != null
        ? i.key
          ? t('queue.key_tag', { k: keyText(i.key) })
          : t('common.key_original')
        : '',
    ]
      .filter(Boolean)
      .join(t('common.sep.comma'));
  const move = spatial(() => root);
  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' && picking && !document.querySelector('dialog[open]')) {
      e.preventDefault();
      picking = false;
      sel = new Set();
      return;
    }
    move(e);
  }
</script>

<svelte:head><title>{list?.name ?? t('playlists.title')}</title></svelte:head>
<svelte:window {onkeydown} />

<main class="page" bind:this={root}>
  {#if covers[0]}<div
      class="bg"
      style:background-color={covers[0].color ?? '#141418'}
      style:background-image={covers[0].path
        ? `url("${fileUrl(covers[0].song_id, covers[0].path)}")`
        : ''}
    ></div>{/if}
  {#if error}<Empty
      title={error === 'not_found' ? t('playlists.gone') : t('playlists.load_failed')}
      hint={error === 'not_found' ? t('playlists.gone_hint') : t(`error.${error}`)}
    >
      {#if error !== 'not_found'}<Button onclick={() => load()}>
          {t('common.retry')}
        </Button>{/if}<Button href="/playlists">{t('playlists.back')}</Button>
    </Empty>
  {:else if list}
    <header>
      <a class="back" href="/playlists"><ArrowLeft size={20} />{t('playlists.back')}</a>
      <div class="hero">
        <div class="cover"><Mosaic {covers} /></div>
        <div class="about">
          <h1>{list.name}</h1>
          <p class="num">
            {[
              items.length
                ? t('playlists.summary', { n: items.length, t: span(total) })
                : t('common.songs_count', { n: 0 }),
              ready.length < items.length
                ? t('playlists.ready', { ready: ready.length, n: items.length })
                : '',
              list.owner && list.owner.id !== me?.id
                ? t('playlists.by', { name: list.owner.name })
                : '',
              t(`playlists.vis.${visibility(list)}`),
            ]
              .filter(Boolean)
              .join(t('common.sep.comma'))}
          </p>
          <div class="act">
            <Button
              variant="primary"
              disabled={!ready.length || !!can.add}
              {busy}
              onclick={() => playAll(false)}
            >
              <ListPlus size={20} />{t('playlists.play')}
            </Button>
            <Button disabled={ready.length < 2 || !!can.add || busy} onclick={() => playAll(true)}>
              <Shuffle size={20} />{t('playlists.shuffle')}
            </Button>
            {#if member}<span class="icons">
                {#if manage}<IconButton
                    label={t('playlists.edit')}
                    onclick={() => (editing = true)}
                  >
                    <Pencil size={21} />
                  </IconButton>{/if}
                {#if member && items.length}<Button
                    variant="ghost"
                    disabled={!ready.length}
                    onclick={() => {
                      target = [];
                      exporting = true;
                    }}
                  >
                    <Upload size={20} />{t('playlists.export')}
                  </Button>{/if}
                {#if manage}<IconButton
                    label={t('playlists.delete')}
                    onclick={() => (deleting = true)}
                  >
                    <Trash2 size={21} />
                  </IconButton>{/if}
              </span>{/if}
          </div>
          {#if can.add}<p class="warn">{whyText(can.add, room.room)}</p>{/if}
          {#if !edit}<p class="dim small">
              {t(member ? 'playlists.readonly' : 'playlists.readonly_guest')}
            </p>{/if}
        </div>
      </div>
    </header>

    {#if items.length}
      <div class={['tools', { picking }]}>
        {#if picking}
          <b class="num" role="status">{t('playlists.selected', { n: sel.size })}</b>
          <Button
            variant="ghost"
            onclick={() =>
              (sel = sel.size === items.length ? new Set() : new Set(items.map((i) => i.id)))}
          >
            {sel.size === items.length ? t('playlists.select_none') : t('playlists.select_all')}
          </Button>
          <span class="gap"></span>
          <Button
            disabled={!chosen.some(isReady) || !!can.add}
            {busy}
            onclick={() => enqueue(chosen)}
          >
            <ListPlus size={20} />{t('playlists.add_selected')}
          </Button>
          <IconButton
            label={t('playlists.to_other')}
            disabled={!songsOf(chosen).length || !member}
            onclick={() => {
              target = chosen;
              other = true;
            }}
          >
            <BookmarkPlus size={21} />
          </IconButton>
          {#if member}<Button
              variant="ghost"
              disabled={!chosen.some(isReady)}
              onclick={() => {
                target = chosen;
                exporting = true;
              }}
            >
              <Upload size={20} />{t('playlists.export')}
            </Button>{/if}
          {#if edit}<IconButton
              label={t('playlists.remove_selected')}
              disabled={!chosen.length}
              onclick={() => remove(chosen)}
            >
              <Trash2 size={21} />
            </IconButton>{/if}
          <span class="done">
            <Button
              variant="ghost"
              onclick={() => {
                picking = false;
                sel = new Set();
              }}
            >
              {t('playlists.select_done')}
            </Button>
          </span>
        {:else}
          {#if edit}<Button onclick={() => (adding = true)}>
              <Plus size={20} />{t('playlists.add_songs')}
            </Button>{/if}
          <Button variant="ghost" onclick={() => (picking = true)}>{t('playlists.select')}</Button>
          {#if edit && dups.length}<span class="gap"></span>
            <p class="dup">
              <span class="num" title={t('playlists.dup_h')}>
                {t('playlists.dup', { n: dups.length })}
              </span><Button variant="ghost" onclick={() => remove(dups)}>
                {t('playlists.dup_clean')}
              </Button>
            </p>{/if}
        {/if}
      </div>
      <Sortable
        {items}
        label={(i) => t('playlists.move', { title: i.song?.title ?? i.job?.title ?? '' })}
        canMove={() => edit && !picking && items.length > 1}
        onmove={order}
        canRemove={() => edit && !picking}
        onremove={(i) => remove([i])}
      >
        {#snippet row(i, n)}{const title = $derived(i.song?.title ?? i.job?.title ?? '')}{const on =
            $derived(sel.has(i.id))}
          <button
            type="button"
            class={['open', { on: picking && on }]}
            role={picking ? 'checkbox' : undefined}
            aria-checked={picking ? on : undefined}
            aria-label={picking
              ? t('playlists.select_one', { title })
              : t('playlists.more', { title })}
            onclick={() => (picking ? toggle(i.id) : (menu = i.id))}
          >
            {#if picking}<i class={{ on }}>
                {#if on}<Check size={16} strokeWidth={3} />{/if}
              </i>{:else}<span class="num n">{n + 1}</span>{/if}
            {#snippet state()}{#if i.job && i.job.state !== 'done'}<small
                  class={['job num', { bad: i.job.state === 'failed' }]}
                >
                  {i.job.state === 'failed'
                    ? t('playlists.failed')
                    : jobText(i.job)}{#if i.job.state !== 'failed'}<u style:--p={i.job.progress}
                    ></u>{/if}
                </small>{:else if i.song && !isReady(i)}<small class="job">
                  {t('playlists.not_ready')}
                </small>{/if}{/snippet}
            {#if i.song}<SongLine song={i.song} note={line(i.song, i)} children={state} />
            {:else}<span class="ph">
                {#if i.job?.thumbnail}<img
                    src={i.job.thumbnail}
                    alt=""
                    referrerpolicy="no-referrer"
                  />{/if}
              </span><span class="txt">
                <b class="cut">{title}</b><small class="cut num">
                  {i.job?.artist}
                </small>{@render state()}
              </span>{/if}
          </button>
          {#if !picking}
            {#if i.song}<IconButton
                label="{t('songs.add')}{t('common.sep.colon')}{title}"
                disabled={!isReady(i) || !!can.add}
                onclick={() => one(i)}
              >
                <Plus size={22} />
              </IconButton>{/if}
            <span class="more">
              <IconButton label={t('playlists.more', { title })} onclick={() => (menu = i.id)}>
                <Ellipsis size={20} />
              </IconButton>
            </span>
          {/if}
        {/snippet}
      </Sortable>
    {:else}<Empty
        title={t('playlists.no_songs')}
        hint={t(edit ? 'playlists.no_songs_hint' : 'playlists.no_songs_view')}
      >
        {#if edit}<Button variant="primary" onclick={() => (adding = true)}>
            {t('playlists.add_songs')}
          </Button><Button href="/import?playlist={params.id}">{t('playlists.import')}</Button>{/if}
      </Empty>{/if}

    <ListForm
      bind:open={editing}
      {list}
      onsaved={(l) => (list = l.items.length || !items.length ? l : { ...l, items })}
    />
    <AddSongs bind:open={adding} {list} onchange={(l) => (list = l)} />
    <Export
      bind:open={exporting}
      songs={songsOf((target.length ? target : items).filter(isReady))}
      skipped={(target.length ? target : items).filter((i) => !isReady(i)).length}
      playlistId={target.length ? null : list.id}
    />
    <AddToPlaylist
      bind:open={other}
      songs={songsOf(target)}
      key={target.length === 1 ? target[0].key : null}
      exclude={list.id}
    />
    <ItemMenu
      {item}
      editable={edit}
      canAdd={!can.add && !!item && isReady(item)}
      canNext={mayNext && !!item && isReady(item)}
      onclose={() => (menu = null)}
      onkey={setKey}
      onaction={(a, i) => {
        if (a === 'add' || a === 'next') one(i, a === 'next');
        else if (a === 'other') {
          target = [i];
          other = true;
        } else void remove([i]);
      }}
    />
    <Sheet bind:open={deleting} title={t('playlists.delete_q', { name: list.name })} center>
      <p class="dim">{t('playlists.delete_h')}</p>
      {#snippet footer()}<Button variant="ghost" onclick={() => (deleting = false)}>
          {t('common.cancel')}
        </Button><Button variant="danger" {busy} onclick={del}>
          {t('playlists.delete')}
        </Button>{/snippet}
    </Sheet>
  {:else}<p class="dim" role="status">{t('common.loading')}</p>{/if}
</main>

<style>
  main {
    position: relative;
    overflow-x: clip;
    max-width: none;
    padding-inline: max(var(--gut), calc((100vw - 1280px) / 2 + var(--gut)));
  }
  .bg {
    position: absolute;
    z-index: -1;
    left: 50%;
    top: 0;
    width: 100vw;
    height: calc(420px * var(--scale));
    transform: translateX(-50%);
    background-size: cover;
    background-position: center;
    opacity: 0.55;
    filter: blur(36px) saturate(1.2);
    -webkit-mask: linear-gradient(rgb(0 0 0 / 0.8), transparent);
    mask: linear-gradient(rgb(0 0 0 / 0.8), transparent);
  }
  .back {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-height: var(--ctl);
    font-weight: 700;
    color: var(--ink-2);
  }
  .back:hover {
    color: var(--ink);
  }
  .hero {
    display: flex;
    align-items: end;
    gap: 32px;
    margin: 12px 0 32px;
  }
  .cover {
    width: calc(200px * var(--scale));
    flex: none;
  }
  .about {
    flex: 1;
  }
  h1 {
    font-size: var(--t-2xl);
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .about > p {
    margin-top: 8px;
    color: var(--ink-2);
  }
  .about .warn {
    color: var(--warn);
  }
  .small {
    font-size: var(--t-sm);
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-top: 20px;
  }
  .icons {
    display: flex;
    gap: 8px;
  }
  .tools {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    min-height: 60px;
    margin-bottom: 6px;
  }
  .picking {
    position: sticky;
    top: var(--nav-h);
    z-index: 6;
    background: var(--bg);
  }
  .gap {
    flex: 1;
  }
  .tools > b {
    font-weight: 700;
  }
  .dup {
    display: flex;
    align-items: center;
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  .open {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 14px;
    min-height: 52px;
    text-align: left;
  }
  .open:hover :global(.txt > b) {
    text-decoration: underline;
    text-underline-offset: 4px;
    text-decoration-thickness: 1px;
  }
  .n {
    width: 28px;
    text-align: right;
    color: var(--ink-3);
    flex: none;
  }
  .txt {
    flex: 1;
  }
  b {
    font-weight: 700;
  }
  .txt b,
  small {
    display: block;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  i {
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    border-radius: 8px;
    border: 2px solid var(--fill-3);
    flex: none;
  }
  i.on {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--on-accent);
  }
  .ph {
    display: block;
    width: 48px;
    height: 48px;
    border-radius: var(--radius);
    background: var(--fill-2);
    overflow: hidden;
    flex: none;
  }
  .ph img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .job {
    position: relative;
    max-width: 260px;
    padding-bottom: 5px;
  }
  .job u {
    position: absolute;
    left: 0;
    bottom: 0;
    width: 100%;
    height: 2px;
    border-radius: 1px;
    background: linear-gradient(90deg, var(--ink) calc(var(--p) * 100%), var(--fill-2) 0);
  }
  .bad {
    color: var(--bad);
  }
  main :global(ol > li) {
    content-visibility: auto;
    contain-intrinsic-size: auto 68px;
  }
  @media (max-width: 759px) {
    .bg {
      height: 380px;
    }
    .hero {
      flex-direction: column;
      align-items: center;
      text-align: center;
      gap: 18px;
      margin: 4px 0 20px;
    }
    .about {
      width: 100%;
    }
    .cover {
      width: 168px;
    }
    h1 {
      font-size: 26px;
    }
    .act {
      justify-content: center;
    }
    .icons {
      width: 100%;
      justify-content: center;
    }
    .n,
    .more {
      display: none;
    }
    .open {
      gap: 12px;
    }
    .picking {
      top: 0;
      margin: 0 calc(var(--gut) * -1) 6px;
      padding: 8px var(--gut);
    }
    .picking > :global(*) {
      order: 2;
    }
    .picking > b,
    .picking > :global(b + *) {
      order: 0;
    }
    .picking > .gap {
      order: 0;
      flex: 1 0 70px;
    }
    .picking > .done {
      order: 1;
    }
  }
</style>
