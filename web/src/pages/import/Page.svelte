<script lang="ts">
  import {
    ListMusic,
    FileMusic,
    FolderOpen,
    HardDrive,
    ListPlus,
    Pencil,
    Search,
    X,
  } from '@lucide/svelte';
  import { onMount, tick } from 'svelte';
  import { go, router } from '@/app/router.svelte';
  import type { ErrorCode, SearchHit } from '@/lib/api';
  import { lang, t } from '@/lib/i18n';
  import { mine } from '@/lib/songs/best.svelte';
  import Level from '@/lib/songs/Level.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Empty from '@/lib/ui/Empty.svelte';
  import { clock } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Rank from '@/lib/ui/Rank.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import { songOf, wantSongs } from '../profile/songs.svelte';
  import { importClosed, tooLong } from './allowed';
  import Archive from './Archive.svelte';
  import Batch from './Batch.svelte';
  import Edit from './Edit.svelte';
  import { fromDrop, fromList } from './files';
  import Jobs from './Jobs.svelte';
  import Review from './Review.svelte';
  import { reviews } from './reviews.svelte';
  import { ACCEPT, isArchive, listKind, urls } from './parse';
  import { listFacts, pageOf, servers, siteName, siteOf } from './servers.svelte';
  import Tools from './Tools.svelte';
  import { enqueue, imports as im, isLive, type Draft } from './store.svelte';

  let input = $state<HTMLInputElement>(),
    files = $state<HTMLInputElement>(),
    folder = $state<HTMLInputElement>(),
    over = $state(0),
    draft = $state<Draft | null>(null),
    edit = $state(false),
    local = $state(false),
    path = $state(''),
    share = '';
  const online = $derived(session.info?.features.online_import !== false),
    views = new Intl.NumberFormat(lang(), { notation: 'compact' });
  const codes = $derived(Object.values(im.errors) as ErrorCode[]),
    runnable = $derived(im.drafts.filter((d) => !d.blocked && !d.song_id)),
    blank = $derived(im.drafts.filter((d) => d.nameless).length),
    siteErrors = $derived(
      (Object.entries(im.errors) as [string, ErrorCode][]).filter(
        ([p]) => im.site === 'all' || im.site === p,
      ),
    ),
    denied = $derived(codes.includes('forbidden') || codes.includes('unauthorized'));

  // Songs already in the library show difficulty and your own rank.
  $effect(() => {
    const ids = im.shown.flatMap((h) => (h.song_id ? [h.song_id] : []));
    if (ids.length) {
      wantSongs(ids);
      mine.want();
    }
  });
  onMount(() => {
    // ?q= comes from the song selection page; title, text and url come from a phone's "Share".
    const p = router.query,
      list = p.get('playlist'),
      shared =
        [p.get('q'), p.get('url'), p.get('text')].filter(Boolean).join(' ') || p.get('title') || '';
    im.setInto(session.me ? list : null);
    if (list) go('/import', true);
    if (shared) {
      share = shared;
      take(shared);
      go('/import', true);
    } else if (matchMedia('(hover: hover)').matches) input?.focus({ preventScroll: true });
    return session.me ? im.use() : undefined;
  });
  /** Someone who shared from a phone but cannot manage the library wants to request a song. */
  $effect(() => {
    if (importClosed() && share) go(`/?q=${encodeURIComponent(share)}`, true);
  });
  /**
   * A single URL is listed first; several URLs or a playlist are expanded and then ticked; anything
   * else is treated as a search.
   */
  function take(text: string) {
    const u = urls(text);
    if (u.length > 1 || (u[0] && listKind(u[0]) === 'list')) {
      im.resolve(u);
      im.q = '';
    } else if (u.length) {
      im.addUrls(u);
      im.q = '';
    } else if (text.trim()) {
      im.q = text.trim().slice(0, 200);
      if (online) im.search(im.q);
    }
  }
  function onpaste(e: ClipboardEvent) {
    if (!session.me || document.querySelector('dialog[open]')) return;
    const el = e.target as HTMLElement,
      field = /^(INPUT|TEXTAREA)$/.test(el.tagName) && el !== input;
    if (field || !e.clipboardData) return;
    if (e.clipboardData.files.length) {
      e.preventDefault();
      im.addFiles(fromList(e.clipboardData.files));
      return;
    }
    const text = e.clipboardData.getData('text');
    if (urls(text).length || el !== input) {
      e.preventDefault();
      take(text);
    }
  }
  const hasFiles = (e: DragEvent) => !!e.dataTransfer?.types.includes('Files');
  async function ondrop(e: DragEvent) {
    over = 0;
    if (!session.me || !e.dataTransfer) return;
    e.preventDefault();
    if (e.dataTransfer.files.length || hasFiles(e)) im.addFiles(await fromDrop(e.dataTransfer));
    else take(e.dataTransfer.getData('text'));
  }
  function open(d: Draft) {
    draft = d;
    edit = true;
  }
  async function start(d: Draft) {
    if (await im.start(d)) toast(t('import.started', { title: d.title || d.name }));
  }
  /**
   * When filling in titles, Enter moves to the next field, and from the last one to the import
   * button.
   */
  function onkeydown(e: KeyboardEvent) {
    if (e.key !== 'Enter' || e.isComposing) return;
    e.preventDefault();
    const all = [...document.querySelectorAll<HTMLElement>('.fill input')],
      i = all.indexOf(e.currentTarget as HTMLElement);
    (
      all[i + 1] ??
      document.querySelector<HTMLElement>('.ready header .b, .ready .go .b:last-child')
    )?.focus();
  }
  function startHit(h: SearchHit) {
    const d = $state(im.fromHit(h));
    start(d);
  }
  function editHit(h: SearchHit) {
    const d = $state(im.fromHit(h));
    open(d);
  }
  function addPath() {
    const v = path.trim().replace(/^"|"$/g, '');
    if (!v) return;
    if (isArchive(v)) {
      toast(t('import.ar.use_files'), 'bad');
      return;
    }
    im.addPath(v);
    path = '';
    local = false;
  }
  /** The songs of an album or playlist go to the checklist above the results. */
  async function openList(h: SearchHit) {
    void im.resolve([h.url]);
    await tick();
    document.getElementById('batch')?.scrollIntoView({ block: 'start' });
  }
</script>

<svelte:head><title>{t('import.title')}</title></svelte:head>
<svelte:window
  onbeforeunload={(e) => {
    if (im.uploading) e.preventDefault();
  }}
  {onpaste}
  ondragenter={(e) => {
    if (hasFiles(e)) over++;
  }}
  ondragleave={(e) => {
    if (hasFiles(e)) over = Math.max(0, over - 1);
  }}
  ondragover={(e) => {
    if (session.me) e.preventDefault();
  }}
  {ondrop}
/>

<main class="page">
  <h1>{t('import.title')}</h1>
  {#if !session.me}<Empty title={t('import.sign_in')} hint={t('import.sign_in_hint')}>
      <Button variant="primary" href="/login">{t('common.sign_in')}</Button>
    </Empty>
  {:else if importClosed()}<Empty title={t('import.forbidden')} hint={t('import.forbidden_hint')}>
      <Button href="/">{t('common.go_songs')}</Button>
    </Empty>
  {:else}
    <form
      class="s"
      role="search"
      onsubmit={(e) => {
        e.preventDefault();
        take(im.q);
        input?.blur();
      }}
    >
      <Search size={24} /><input
        bind:this={input}
        bind:value={im.q}
        type="search"
        enterkeyhint="search"
        autocomplete="off"
        spellcheck="false"
        autocapitalize="off"
        placeholder={t('import.input')}
        aria-label={t('import.input')}
      />
      {#if im.q}<IconButton
          label={t('import.clear')}
          onclick={() => {
            im.clear();
            input?.focus();
          }}
        >
          <X size={20} />
        </IconButton><Button variant="primary" type="submit">
          {urls(im.q).length ? t('import.start') : t('import.go')}
        </Button>{/if}
    </form>
    <div class="tools">
      <Button onclick={() => files?.click()}>
        <FileMusic size={20} />{t('import.files')}
      </Button><span class="desk">
        <Button onclick={() => folder?.click()}>
          <FolderOpen size={20} />{t('import.folder')}
        </Button>
      </span>
      {#if session.isOwner}<Button pressed={local} onclick={() => (local = !local)}>
          <HardDrive size={20} />{t('import.path')}
        </Button>{/if}
      <input
        bind:this={files}
        type="file"
        multiple
        accept="{ACCEPT},.lrc,.txt,audio/*,video/*"
        hidden
        onchange={(e) => {
          im.addFiles(fromList(e.currentTarget.files));
          e.currentTarget.value = '';
        }}
      />
      <input
        bind:this={folder}
        type="file"
        multiple
        hidden
        webkitdirectory
        onchange={(e) => {
          im.addFiles(fromList(e.currentTarget.files));
          e.currentTarget.value = '';
        }}
      />
    </div>
    {#if im.into}<p class="into">
        <ListMusic size={20} aria-hidden="true" /><span>
          {t('import.into', { name: im.into.name })}
        </span><IconButton label={t('import.into_off')} onclick={() => im.setInto(null)}>
          <X size={20} />
        </IconButton>
      </p>{/if}
    {#if local}<form
        class="path"
        onsubmit={(e) => {
          e.preventDefault();
          addPath();
        }}
      >
        <input
          bind:value={path}
          aria-label={t('import.path_label')}
          placeholder={t('import.path_ph')}
          spellcheck="false"
          autocomplete="off"
          {@attach (el: HTMLElement) => el.focus()}
        /><Button type="submit" disabled={!path.trim()}>{t('import.path_add')}</Button>
      </form>{/if}
    {#if !online}<p class="warn">
        {t('import.online_off')}{t('common.sep.stop')}{t('import.online_off_hint')}
      </p>{/if}

    <div class="cols">
      <div class="left">
        {#snippet lists()}<Review />{#if im.batch}<Batch
              b={im.batch}
            />{/if}{#each im.packs as p (p.key)}<Archive {p} />{/each}{/snippet}
        {#if im.need.length}<Tools />{/if}
        {#if !im.searchFirst}{@render lists()}{:else if reviews.mine.length}<p>
            <a
              class="exp"
              href="#confirm"
              onclick={(e) => {
                e.preventDefault();
                const el = document.getElementById('confirm');
                el?.scrollIntoView({ block: 'start' });
                el?.focus({ preventScroll: true });
              }}
            >
              {t('import.review.count', { n: reviews.mine.length })}
            </a>
          </p>{/if}
        {#if im.drafts.length}
          <section class="ready">
            <header>
              <h2>{t('import.ready')}</h2>
              {#if runnable.length > 1}<Button variant="primary" onclick={() => im.startAll()}>
                  {t('import.start_all', { n: runnable.length })}
                </Button>{/if}
            </header>
            {#if blank}<p class="how">{t('import.blank', { n: blank })}</p>{/if}
            <ul>
              {#each im.drafts as d (d.key)}
                <li>
                  {#if d.thumbnail}<span class="pic">
                      <img
                        src={d.thumbnail}
                        alt=""
                        referrerpolicy="no-referrer"
                        onerror={(e) =>
                          ((e.currentTarget as HTMLElement).style.visibility = 'hidden')}
                      />
                    </span>{/if}
                  <div class="tx">
                    <b class="cut">{(!d.nameless && d.title) || d.name}</b>{#if d.nameless}<span
                        class="fill"
                      >
                        <input
                          bind:value={d.title}
                          disabled={d.busy}
                          maxlength={300}
                          placeholder={t('import.form.title')}
                          aria-label="{t('import.form.title')}{t('common.sep.colon')}{d.name}"
                          autocomplete="off"
                          {onkeydown}
                        /><input
                          bind:value={d.artist}
                          disabled={d.busy}
                          maxlength={300}
                          placeholder={t('import.form.artist')}
                          aria-label="{t('import.form.artist')}{t('common.sep.colon')}{d.name}"
                          autocomplete="off"
                          {onkeydown}
                        />
                      </span>{/if}<small class="cut">
                      {[
                        d.nameless ? '' : d.artist,
                        d.nameless ? '' : siteName(d.kind),
                        d.lyrics ? t('import.has_lyrics') : '',
                      ]
                        .filter(Boolean)
                        .join(t('common.sep.comma'))}
                    </small>{#if d.busy && d.file}<small class="num" role="status">
                        {t('import.uploading', { n: Math.round(d.sent * 100) })}
                      </small>{/if}{#if d.list}<small>
                        {t('import.one_of_list')}<button
                          class="exp"
                          onclick={() => {
                            im.drop(d.key);
                            im.resolve([d.list!]);
                          }}
                        >
                          {t('import.expand')}
                        </button>
                      </small>{/if}{#if d.peeking}<small role="status">
                        {t('import.peeking')}
                      </small>{/if}{#if d.error}<small class="err" role="alert">
                        {d.error}
                      </small>{/if}
                  </div>
                  <div class="go">
                    {#if !d.blocked && !d.song_id}<IconButton
                        label="{t('import.edit')}{t('common.sep.colon')}{d.title || d.name}"
                        disabled={d.busy}
                        onclick={() => open(d)}
                      >
                        <Pencil size={20} />
                      </IconButton>{/if}<IconButton
                      label="{t('import.remove')}{t('common.sep.colon')}{d.title || d.name}"
                      onclick={() => im.drop(d.key)}
                    >
                      <X size={20} />
                    </IconButton>{#if d.song_id}<span class="ok">
                        {t('import.in_library')}
                      </span><Button
                        onclick={() => {
                          enqueue(d.song_id!, d.name);
                          im.drop(d.key);
                        }}
                      >
                        <ListPlus size={20} />{t('import.add')}
                      </Button>{:else if !d.blocked}<Button
                        variant={runnable.length > 1 ? 'soft' : 'primary'}
                        busy={d.busy}
                        disabled={d.busy}
                        onclick={() => start(d)}
                      >
                        {t('import.keep_new')}
                      </Button>{/if}
                  </div>
                </li>{/each}
            </ul>
          </section>
        {/if}

        {#if denied}<Empty title={t('import.forbidden')} hint={t('import.forbidden_hint')} />
        {:else if im.searched && online}
          <section aria-busy={im.waiting.length > 0}>
            <header>
              <h2 class="sr">{t('import.results')}</h2>
              <Segmented
                label={t('import.results')}
                bind:value={im.site}
                options={[
                  { value: 'all', label: t('import.all') },
                  { value: 'youtube', label: t('import.youtube') },
                  { value: 'bilibili', label: t('import.bilibili') },
                  ...servers.list.map((s) => ({ value: s.id, label: s.name })),
                ]}
              />
            </header>
            <div role="status">
              {#each im.waiting as p (p)}<p class="wait">
                  {t('import.searching_site', { p: siteName(p) })}{#if p === 'youtube'}<span>
                      {t('import.slow_site')}
                    </span>{/if}
                </p>{/each}
            </div>
            {#each siteErrors.filter(([, c]) => c !== 'tools_missing') as [p, code] (p)}<p
                class="warn"
              >
                {(p === 'youtube' || p === 'bilibili') &&
                (code === 'source_unavailable' || code === 'internal')
                  ? t('import.site_down', { p: siteName(p) })
                  : t('import.one_failed', { p: siteName(p), e: t(`error.${code}`) })}
              </p>{/each}
            {#if im.shown.length}<p class="how">{t('import.how')}</p>
              <ul class="hits">
                {#each im.shown as h (h.url)}{const job = $derived(im.jobOf(h.url))}{const s =
                    $derived(h.song_id ? songOf(h.song_id) : null)}{const rank = $derived(
                    h.song_id ? mine.rank(h.song_id) : undefined,
                  )}{const long = $derived(h.list ? null : tooLong(h.duration_ms))}
                  <li>
                    <svelte:element
                      this={pageOf(h) ? 'a' : 'span'}
                      class="pic"
                      href={pageOf(h)}
                      target="_blank"
                      rel="noreferrer"
                      tabindex="-1"
                      aria-hidden="true"
                    >
                      {#if h.thumbnail}<img
                          src={h.thumbnail}
                          alt=""
                          loading="lazy"
                          referrerpolicy="no-referrer"
                          onerror={(e) =>
                            ((e.currentTarget as HTMLElement).style.visibility = 'hidden')}
                        />{/if}{#if h.duration_ms}<span class="num">
                          {clock(h.duration_ms)}
                        </span>{/if}
                    </svelte:element>
                    <div class="tx">
                      <b title={h.title}>{h.title}</b><small class="num">
                        {#if rank}<span class="sr">{t('songs.best')} </span><Rank
                            {rank}
                            size={15}
                          />{' '}{/if}{[
                          siteName(siteOf(h)),
                          ...listFacts(h),
                          h.uploader,
                          h.album,
                          h.views ? t('import.views', { n: views.format(h.views) }) : '',
                        ]
                          .filter(Boolean)
                          .join(t('common.sep.comma'))}
                      </small>{#if long}<small class="long">{long}</small>{/if}
                    </div>
                    <div class="go">
                      {#if h.list}<Button onclick={() => openList(h)}>
                          {t('import.choose')}
                        </Button>
                      {:else if h.song_id}{#if s}<span class="lv">
                            <Level song={s} />
                          </span>{/if}<span class="ok">
                          {t('import.in_library')}
                        </span><Button
                          disabled={!!long}
                          onclick={() => enqueue(h.song_id!, h.title)}
                        >
                          <ListPlus size={20} />{t('import.add')}
                        </Button>
                      {:else if job && isLive(job)}<span class="dim num">
                          {job.temporary ? t('import.preparing') : t('import.importing')}
                          {Math.round(job.progress * 100)}%
                        </span>
                      {:else}<IconButton
                          label="{t('import.edit')}{t('common.sep.colon')}{h.title}"
                          disabled={!!long}
                          onclick={() => editHit(h)}
                        >
                          <Pencil size={20} />
                        </IconButton><Button disabled={!!long} onclick={() => startHit(h)}>
                          {t('import.keep_new')}
                        </Button>{/if}
                    </div>
                  </li>
                {/each}
              </ul>
            {:else if im.waiting.length}<ul class="hits skel" aria-label={t('common.loading')}>
                {#each { length: 5 }, i (i)}<li>
                    <span class="pic"></span>
                    <div class="tx"><i></i><i></i></div>
                  </li>{/each}
              </ul>
            {:else if !siteErrors.length}<Empty
                title={t('import.none', { q: im.searched })}
                hint={t('import.none_hint')}
              />{/if}
          </section>
        {:else if !im.drafts.length && !im.batch && !im.packs.length}<p class="tip desk">
            {#if online}{t('import.paste_hint')}{/if}{t('import.drop_hint')}
          </p>{/if}
        {#if im.searchFirst}{@render lists()}{/if}
      </div>

      <Jobs />
    </div>
  {/if}
</main>
{#if over && session.me}<div class="drop" aria-hidden="true"><p>{t('import.drop')}</p></div>{/if}
<Edit bind:open={edit} {draft} onstart={start} />

<style>
  h1 {
    margin-bottom: 14px;
  }
  .s {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: calc(60px * var(--scale));
    border-bottom: 2px solid rgb(255 255 255 / 0.34);
    transition: border-color 0.18s;
  }
  .s:focus-within {
    border-color: #fff;
  }
  .s input {
    flex: 1;
    align-self: stretch;
    min-height: 44px;
    border: 0;
    background: none;
    outline: 0;
    font-size: calc(22px * var(--scale));
    font-weight: 700;
    appearance: none;
    caret-color: var(--accent);
  }
  input::placeholder {
    color: var(--ink-2);
    font-weight: 500;
  }
  .s input::-webkit-search-cancel-button {
    display: none;
  }
  .tools {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    margin-top: 16px;
  }
  .into {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 12px 0 0;
    font-weight: 700;
  }
  .how {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .how {
    margin-top: 10px;
  }
  .path {
    display: flex;
    gap: 10px;
    margin-top: 14px;
    max-width: 760px;
  }
  .path input {
    flex: 1;
    min-height: var(--ctl);
    padding: 0 16px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--fill);
  }
  .path input:focus {
    outline: 0;
    border-color: rgb(255 255 255 / 0.6);
  }
  .warn {
    color: var(--warn);
    margin-top: 14px;
    font-size: var(--t-sm);
    max-width: 70ch;
  }
  .err {
    color: var(--bad) !important;
  }
  .ok {
    color: var(--good);
    font-size: var(--t-xs);
    white-space: nowrap;
  }
  .cols {
    display: grid;
    grid-template-columns: minmax(0, 1fr) calc(400px * var(--scale));
    gap: calc(56px * var(--scale));
    margin-top: 32px;
    align-items: start;
  }
  .left {
    display: grid;
    gap: 40px;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: var(--ctl);
    gap: 16px;
  }
  .tip {
    color: var(--ink-2);
    max-width: 52ch;
    line-height: 1.8;
  }
  .tx {
    display: grid;
    gap: 3px;
    align-content: center;
  }
  .tx b {
    font-weight: 700;
  }
  .tx small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .tx .long {
    color: var(--warn);
  }
  .ready li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 16px;
    padding: 10px 0;
  }
  .ready .pic {
    flex: none;
    width: calc(112px * var(--scale));
  }
  .ready .tx {
    flex: 1 1 0;
    min-width: 0;
  }
  .fill {
    display: grid;
    grid-template-columns: minmax(0, 1.3fr) minmax(0, 1fr);
    gap: 8px;
    margin: 4px 12px 2px 0;
  }
  .fill input {
    min-width: 0;
    min-height: var(--ctl);
    padding: 0 14px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--fill);
    caret-color: var(--accent);
  }
  .fill input:focus {
    outline: 0;
    border-color: rgb(255 255 255 / 0.6);
  }
  .exp {
    min-height: 32px;
    margin-left: 10px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--ink);
    font-weight: 700;
    text-decoration: underline;
    text-underline-offset: 4px;
    cursor: pointer;
  }
  a.exp {
    display: inline-grid;
    align-items: center;
    min-height: var(--ctl);
    margin: 0;
  }
  .hits {
    margin-top: 10px;
  }
  .hits li {
    display: grid;
    grid-template-columns: calc(176px * var(--scale)) minmax(0, 1fr) auto;
    align-items: center;
    gap: 20px;
    padding: 10px 0;
  }
  .pic {
    position: relative;
    aspect-ratio: 16 / 9;
    border-radius: var(--radius);
    overflow: hidden;
    background: var(--fill);
  }
  .pic img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .pic span {
    position: absolute;
    right: 6px;
    bottom: 6px;
    padding: 0 6px;
    border-radius: 5px;
    background: rgb(0 0 0 / 0.78);
    font-size: 14px;
    font-weight: 700;
  }
  .hits .tx b {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .go {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .lv {
    margin-right: 6px;
    font-size: calc(18px * var(--scale));
  }
  .wait {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 12px;
    margin-top: 10px;
    font-size: var(--t-sm);
    font-weight: 700;
  }
  .wait::before {
    content: '';
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: var(--accent);
    animation: beat 1s ease-in-out infinite alternate;
  }
  .wait span {
    color: var(--ink-2);
    font-weight: 400;
  }
  @keyframes beat {
    to {
      opacity: 0.25;
    }
  }
  .skel .tx {
    gap: 10px;
  }
  .skel i {
    height: 16px;
    border-radius: 5px;
    background: var(--fill);
  }
  .skel i:last-child {
    width: 45%;
  }
  .drop {
    position: fixed;
    inset: 0;
    z-index: 40;
    display: grid;
    place-content: center;
    background: rgb(6 6 7 / 0.86);
    pointer-events: none;
  }
  .drop::before {
    content: '';
    position: absolute;
    inset: 20px;
    border: 2px dashed rgb(255 255 255 / 0.5);
    border-radius: 24px;
  }
  .drop p {
    font-size: var(--t-xl);
    font-weight: 900;
  }
  @media (max-width: 1099px) {
    .cols {
      grid-template-columns: minmax(0, 1fr);
      gap: 36px;
    }
  }
  @media (max-width: 759px) {
    .desk {
      display: none;
    }
    .s {
      min-height: 52px;
      border: 0;
      background: var(--fill-2);
      border-radius: 12px;
      padding: 0 4px 0 14px;
      gap: 8px;
    }
    .s input {
      font-size: 17px;
    }
    .cols {
      margin-top: 24px;
    }
    .hits li {
      grid-template-columns: 132px minmax(0, 1fr);
      gap: 8px 14px;
      align-items: start;
    }
    .go {
      grid-column: 1 / -1;
      justify-content: flex-end;
    }
    .ready .go {
      flex: 1 1 100%;
    }
    .path {
      flex-wrap: wrap;
    }
    .path input {
      flex: 1 1 100%;
    }
  }
</style>
