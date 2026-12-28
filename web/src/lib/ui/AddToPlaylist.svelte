<script lang="ts">
  import { ChevronRight, Plus } from '@lucide/svelte';
  import { api, ApiFail, type Playlist, type Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { canEdit, split } from '@/lib/playlists';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from './Button.svelte';
  import Field from './Field.svelte';
  import Sheet from './Sheet.svelte';
  import { spatial } from './spatial';

  /**
   * "Add to playlist" menu. Songs already in the playlist prompt first. `exclude` is a playlist not
   * to list (the current one). `ondone` is called after everything is added.
   */
  let {
    open = $bindable(false),
    songs,
    key = null,
    exclude,
    ondone,
  }: {
    open?: boolean;
    songs: Song[];
    key?: number | null;
    exclude?: string;
    ondone?: () => void;
  } = $props();
  let lists = $state.raw<Playlist[] | null>(null),
    failed = $state(false),
    busy = $state<string | null>(null),
    naming = $state(false),
    name = $state(''),
    ask = $state.raw<{ list: Playlist; fresh: Song[]; dup: Song[] } | null>(null),
    root = $state<HTMLElement>();
  const me = $derived(session.me?.profile),
    member = $derived(!!me && me.role !== 'guest');

  async function load() {
    failed = false;
    try {
      const l = await api.playlists();
      lists = l.filter((x) => x.id !== exclude && canEdit(x, me));
    } catch {
      failed = true;
    }
  }
  $effect(() => {
    if (open) {
      ask = null;
      naming = false;
      name = '';
      lists = null;
      busy = null;
      if (member) void load();
    }
  });
  const fail = (e: unknown) =>
    toast(t(`error.${e instanceof ApiFail ? e.code : 'internal'}`), 'bad');
  async function pick(l: Playlist) {
    if (busy) return;
    busy = l.id;
    try {
      const full = await api.playlist(l.id),
        s = split(songs, full.items);
      if (s.dup.length) ask = { list: l, ...s };
      else await add(l, s.fresh);
    } catch (e) {
      fail(e);
    }
    busy = null;
  }
  async function add(l: Playlist, which: Song[]) {
    busy = l.id;
    let n = 0;
    try {
      for (const s of which) {
        await api.addToPlaylist(l.id, s.id, songs.length === 1 ? key : null);
        n++;
      }
    } catch (e) {
      fail(e);
    }
    busy = null;
    if (!n) return;
    toast(
      songs.length === 1
        ? t('playlists.added_to', { name: l.name })
        : t('playlists.added_to_n', { n, name: l.name }),
    );
    if (n === which.length) {
      open = false;
      ondone?.();
    }
  }
  async function create(e: SubmitEvent) {
    e.preventDefault();
    const n = name.trim();
    if (!n || busy) return;
    busy = 'new';
    try {
      const l = await api.createPlaylist({ name: n, shared: false, collaborative: false });
      lists = [l, ...(lists ?? [])];
      naming = false;
      await add(l, split(songs, []).fresh);
    } catch (x) {
      fail(x);
    }
    busy = null;
  }
  const move = spatial(() => root);
</script>

<svelte:window
  onkeydown={(e) => {
    if (open) move(e);
  }}
/>

<Sheet
  bind:open
  title={songs.length > 1 ? t('playlists.add_to_n', { n: songs.length }) : t('playlists.add_to')}
  center
>
  <div class="menu" bind:this={root}>
    {#if session.isPending}<p class="dim">{t('error.approval_pending')}</p>
    {:else if !member}<p class="dim">{t('playlists.guest_add')}</p>
      <Button href="/login">{t('common.sign_in')}</Button>
    {:else if ask}
      <p>
        <b>
          {songs.length > 1
            ? t('playlists.exists_n', { name: ask.list.name, n: ask.dup.length })
            : t('playlists.exists', { name: ask.list.name })}
        </b>
      </p>
      <div class="act">
        {#if ask.fresh.length}<Button
            variant="primary"
            busy={!!busy}
            onclick={() => ask && add(ask.list, ask.fresh)}
          >
            {t('playlists.skip_dups')}
          </Button>{/if}<Button busy={!!busy} onclick={() => ask && add(ask.list, songs)}>
          {t('playlists.add_anyway')}
        </Button><Button variant="ghost" onclick={() => (ask = null)}>{t('common.cancel')}</Button>
      </div>
    {:else}
      {#if naming}<form
          onsubmit={create}
          {@attach (f: HTMLFormElement) => f.querySelector('input')?.focus()}
        >
          <Field label={t('playlists.name')} bind:value={name} maxlength={80} autocomplete="off" />
          <div class="act">
            <Button variant="primary" type="submit" disabled={!name.trim()} busy={busy === 'new'}>
              {t('playlists.new_and_add')}
            </Button><Button variant="ghost" onclick={() => (naming = false)}>
              {t('common.cancel')}
            </Button>
          </div>
        </form>
      {:else}<button type="button" class="row" onclick={() => (naming = true)}>
          <i><Plus size={20} /></i><b>{t('playlists.create')}</b>
        </button>{/if}
      {#if failed}<p class="dim">{t('playlists.load_failed')}</p>
        <Button onclick={load}>{t('common.retry')}</Button>
      {:else if !lists}<p class="dim">{t('common.loading')}</p>
      {:else if lists.length}<ul>
          {#each lists as l (l.id)}<li>
              <button
                type="button"
                class="row"
                disabled={!!busy}
                aria-busy={busy === l.id}
                onclick={() => pick(l)}
              >
                <span>
                  <b class="cut">{l.name}</b><small class="num">
                    {[
                      t('common.songs_count', { n: l.count }),
                      l.owner && l.owner.id !== me?.id
                        ? t('playlists.by', { name: l.owner.name })
                        : '',
                    ]
                      .filter(Boolean)
                      .join(t('common.sep.comma'))}
                  </small>
                </span><ChevronRight size={20} />
              </button>
            </li>{/each}
        </ul>{/if}
    {/if}
  </div>
</Sheet>

<style>
  .menu {
    display: grid;
    gap: 12px;
  }
  .menu > :global(a) {
    justify-self: start;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 14px;
    width: 100%;
    min-height: 56px;
    text-align: left;
  }
  .row:hover b {
    text-decoration: underline;
    text-underline-offset: 4px;
    text-decoration-thickness: 1px;
  }
  .row:disabled {
    opacity: 0.5;
  }
  .row span {
    flex: 1;
  }
  .row :global(svg) {
    flex: none;
    color: var(--ink-2);
  }
  i {
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    border-radius: var(--radius);
    background: var(--fill-2);
  }
  b {
    display: block;
    font-weight: 700;
  }
  small {
    display: block;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  ul {
    border-top: 1px solid var(--line);
    padding-top: 6px;
  }
  form {
    display: grid;
    gap: 12px;
    padding-bottom: 8px;
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
</style>
