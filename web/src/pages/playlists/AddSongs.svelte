<script lang="ts">
  import { Check, Plus, Search } from '@lucide/svelte';
  import { api, ApiFail, type Playlist, type Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { mine } from '@/lib/songs/best.svelte';
  import SongLine from '@/lib/songs/SongLine.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';

  /**
   * Add songs from the library. Songs already in the playlist are marked and can still be added
   * again if needed.
   */
  let {
    open = $bindable(false),
    list,
    onchange,
  }: { open?: boolean; list: Playlist; onchange: (l: Playlist) => void } = $props();
  let q = $state(''),
    items = $state.raw<Song[]>([]),
    cursor = $state<string | null>(null),
    loading = $state(false),
    failed = $state(false),
    busy = $state.raw<Set<string>>(new Set()),
    timer: ReturnType<typeof setTimeout>,
    abort: AbortController | undefined;
  const have = $derived(new Set(list.items.map((i) => i.song?.id)));
  async function load(more = false) {
    abort?.abort();
    const a = (abort = new AbortController());
    loading = true;
    failed = false;
    try {
      const r = await api.songs(
        { q: q.trim(), sort: 'added', limit: 60, cursor: more ? cursor : null },
        a.signal,
      );
      if (a.signal.aborted) return;
      items = more
        ? [...items, ...r.items.filter((s) => !items.some((x) => x.id === s.id))]
        : r.items;
      cursor = r.next_cursor ?? null;
    } catch (e) {
      if ((e as Error).name === 'AbortError') return;
      failed = true;
    }
    loading = false;
  }
  $effect(() => {
    if (open) {
      q = '';
      items = [];
      mine.want();
      void load();
    } else abort?.abort();
  });
  async function add(s: Song) {
    if (busy.has(s.id)) return;
    busy = new Set([...busy, s.id]);
    try {
      onchange(await api.addToPlaylist(list.id, s.id));
      toast(t('playlists.added', { title: s.title }));
    } catch (e) {
      toast(t(`error.${e instanceof ApiFail ? e.code : 'internal'}`), 'bad');
    }
    busy = new Set([...busy].filter((x) => x !== s.id));
  }
</script>

<Sheet bind:open title={t('playlists.add_songs')}>
  <label class="s">
    <Search size={20} /><input
      bind:value={q}
      type="search"
      enterkeyhint="search"
      autocomplete="off"
      spellcheck="false"
      placeholder={t('playlists.search')}
      aria-label={t('playlists.search')}
      oninput={() => {
        clearTimeout(timer);
        timer = setTimeout(() => load(), 160);
      }}
      {@attach (i: HTMLInputElement) => {
        if (innerWidth >= 760) i.focus();
      }}
    />
  </label>
  {#if failed}<p class="dim">{t('songs.load_failed')}</p>
    <Button onclick={() => load()}>{t('common.retry')}</Button>
  {:else if items.length}
    <ul>
      {#each items as s (s.id)}{const on = $derived(have.has(s.id))}
        <li>
          <SongLine
            song={s}
            note={on ? t('playlists.in_list') : undefined}
            length={!on}
          />{#if on}<Check size={18} aria-hidden="true" />{/if}<IconButton
            label={t(on ? 'playlists.add_again' : 'playlists.add_one', { title: s.title })}
            disabled={busy.has(s.id)}
            onclick={() => add(s)}
          >
            <Plus size={22} />
          </IconButton>
        </li>{/each}
    </ul>
    {#if cursor}<Button wide busy={loading} onclick={() => load(true)}>
        {t('playlists.more_results')}
      </Button>{/if}
  {:else if !loading}<p class="dim none">
      {q.trim() ? t('playlists.search_none', { q: q.trim() }) : t('songs.empty')}
    </p>{/if}
  {#snippet footer()}<Button variant="ghost" href="/import?playlist={list.id}">
      {t('playlists.import')}
    </Button>{/snippet}
</Sheet>

<style>
  .s {
    position: sticky;
    top: -4px;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: 12px;
    height: 48px;
    padding: 0 16px;
    border-radius: 12px;
    background: #1c1c20;
    margin-bottom: 8px;
  }
  .s:focus-within {
    outline: 2px solid rgb(255 255 255 / 0.6);
  }
  input {
    flex: 1;
    border: 0;
    background: none;
    outline: 0;
    appearance: none;
    caret-color: var(--accent);
  }
  input::placeholder {
    color: var(--ink-2);
  }
  input::-webkit-search-cancel-button {
    display: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 7px 0;
  }
  li > :global(svg) {
    color: var(--ink-2);
    flex: none;
  }
  .none {
    padding: 40px 0;
    text-align: center;
    overflow-wrap: anywhere;
  }
</style>
