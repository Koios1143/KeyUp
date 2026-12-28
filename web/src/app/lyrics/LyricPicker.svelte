<script lang="ts">
  import { ChevronDown, Search, Undo2 } from '@lucide/svelte';
  import { tick } from 'svelte';
  import { slide } from 'svelte/transition';
  import {
    api,
    ApiFail,
    get,
    songFix,
    type ConfirmRequest,
    type ErrorCode,
    type ImportJob,
    type LyricCandidate,
    type SongFix,
  } from '@/lib/api';
  import { errorText } from '@/lib/api/error';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import { socket } from '@/lib/state/socket';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Cover from '@/lib/ui/Cover.svelte';
  import { lyricsTooBig } from '@/lib/ui/lyrics';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import WrongLyrics from '@/pages/song/WrongLyrics.svelte';
  import { router } from '@/app/router.svelte';
  import { picker } from './picker.svelte';
  import { choices, gapOf, keyOf, type Choice } from './rank';

  /**
   * List lyrics by how well they match the singing; one tap switches. The song being sung switches
   * at once too.
   */
  const id = $derived(picker.song?.id),
    stage = $derived(router.path.startsWith('/stage'));
  let song = $state.raw(picker.song),
    info = $state.raw<SongFix | null>(null),
    job = $state.raw<ImportJob | null>(null),
    error = $state<ErrorCode | null>(null),
    found = $state.raw<LyricCandidate[] | null>(null);
  let peek = $state<string | null>(null),
    panel = $state<'paste' | 'search' | null>(null),
    text = $state(''),
    query = $state(''),
    searching = $state(false),
    busy = $state<string | null>(null),
    name = $state(''),
    box = $state<HTMLElement>();
  const list = $derived(info ? choices(info.review, found ?? []) : []),
    best = $derived(list.find((c) => !c.now)),
    heard = $derived(list.some((c) => c.match_score != null)),
    hidden = $derived(!!song?.hide_lyrics);

  async function load(x: string) {
    error = null;
    try {
      const [s, i] = await Promise.all([api.song(x), songFix.read(x)]),
        j = i.job_id ? await get<ImportJob>(`/imports/${i.job_id}`).catch(() => null) : null;
      if (id !== x) return;
      song = s;
      info = i;
      job = j;
      query ||= i.review.query;
    } catch (e) {
      if (id === x) error = e instanceof ApiFail ? e.code : 'internal';
    }
  }
  $effect(() => {
    const x = id;
    if (!picker.shown || !x) return;
    song = picker.song;
    info = null;
    job = null;
    found = null;
    peek = null;
    panel = null;
    text = '';
    query = '';
    busy = null;
    void load(x);
  });
  // Lyrics that need retiming are processed in the background and swapped in when ready.
  $effect(() => {
    const j = job;
    if (!j || !picker.shown) return;
    const see = (n: ImportJob) => {
      if (n.id !== job?.id) return;
      if (!['done', 'failed', 'cancelled'].includes(n.state)) {
        job = n;
        return;
      }
      job = null;
      if (n.state === 'done') done();
      else if (n.state === 'failed')
        toast(t('order.lyrics.failed', { why: t(`error.${n.error?.code ?? 'internal'}`) }), 'bad');
      if (id) void load(id);
    };
    const off = socket.on('job', (m) => see(m.job)),
      timer = setInterval(() => void get<ImportJob>(`/imports/${j.id}`).then(see, () => {}), 2500);
    return () => {
      off();
      clearInterval(timer);
    };
  });
  const done = () => toast(name ? t('order.lyrics.applied', { name }) : t('order.lyrics.pasted'));

  async function apply(key: string, body: Partial<ConfirmRequest>, label: string, say?: string) {
    if (busy || !id || !info) return;
    busy = key;
    name = label;
    const x = id;
    try {
      const a = await songFix.apply(x, {
        ...body,
        now: true,
        ...(info.edited && (body.lyrics || body.candidate) ? { discard_edits: true } : {}),
      });
      if (id !== x) return;
      song = a.song;
      job = a.job ?? null;
      panel = null;
      text = '';
      if (a.job) box?.scrollIntoView({ block: 'start', behavior: 'smooth' });
      if (say) toast(say);
      else if (!a.job) done();
      await load(x);
    } catch (e) {
      toast(
        e instanceof ApiFail && e.code === 'conflict' ? t('editor.wrong.newer') : errorText(e),
        'bad',
      );
      if (id === x) await load(x);
    }
    busy = null;
  }
  const use = (c: Choice) =>
    apply(
      keyOf(c),
      { candidate: { origin: c.origin, external_id: c.external_id } },
      t(`editor.origin.${c.origin}`),
    );
  const hide = (on: boolean) =>
    apply('hide', { hide_lyrics: on }, '', t(on ? 'order.lyrics.hidden' : 'order.lyrics.shown'));
  async function undo() {
    if (!id || busy) return;
    busy = 'undo';
    const x = id;
    try {
      const a = await songFix.undo(x, { discard_edits: true });
      song = a.song;
      job = a.job ?? null;
      toast(t('order.lyrics.undone'));
      await load(x);
    } catch (e) {
      toast(
        e instanceof ApiFail && e.code === 'conflict' ? t('editor.wrong.undo_busy') : errorText(e),
        'bad',
      );
    }
    busy = null;
  }
  async function search() {
    const x = id,
      q = query.trim();
    if (!x || !q || searching) return;
    searching = true;
    try {
      const r = await songFix.search(x, { query: q });
      if (id === x)
        found = [
          ...new Map([...(found ?? []), ...r.candidates].map((c) => [keyOf(c), c])).values(),
        ];
    } catch (e) {
      toast(errorText(e), 'bad');
    }
    searching = false;
  }
  async function toggle(p: 'paste' | 'search') {
    panel = panel === p ? null : p;
    await tick();
    box?.querySelector<HTMLElement>(p === 'paste' ? 'textarea' : 'input')?.focus();
  }
  const about = (c: Choice) => {
    const g = gapOf(c, info!.review.duration_ms);
    return [
      c.origin === 'user'
        ? ''
        : t(`order.lyrics.sync.${c.has_word_sync ? 'word' : c.has_line_sync ? 'line' : 'none'}`),
      g === null
        ? ''
        : g === 0
          ? t('order.lyrics.same')
          : t(g > 0 ? 'order.lyrics.longer' : 'order.lyrics.shorter', { n: Math.abs(g) }),
    ].filter(Boolean);
  };
  const lines = (c: Choice) =>
    c.preview
      .split('\n')
      .map((l) => l.trim())
      .filter(Boolean)
      .slice(0, 6);
</script>

<Sheet bind:open={picker.shown} title={t('order.lyrics.title')}>
  <div bind:this={box}>
    {#if song}<div class="song">
        <Cover song={song as never} size={64} /><span>
          <b>{song.title}</b><small class="cut">{song.artist || t('songs.no_artist')}</small>
        </span>
      </div>{/if}
    {#if error}
      <p class="note">
        {t(
          error === 'forbidden' || error === 'unauthorized'
            ? 'order.lyrics.no_access'
            : 'order.lyrics.load_failed',
        )}
      </p>
      <div class="act">
        {#if song && (error === 'forbidden' || error === 'unauthorized')}<WrongLyrics
            {song}
            variant="soft"
            mark
            onpick={() => (picker.shown = false)}
          />{:else}<Button onclick={() => id && load(id)}>{t('common.retry')}</Button>{/if}
      </div>
    {:else if !info}<p class="note" role="status">{t('common.loading')}</p>
    {:else}
      {#if job}<div class="job" role="status">
          <p class="num">
            {t(name ? 'order.lyrics.working' : 'order.lyrics.working_own', {
              name,
              n: Math.round(job.progress * 100),
            })}
          </p>
          <i style:--p={job.progress}></i><small>{t('order.lyrics.working_h')}</small>
        </div>
      {:else}<p class="note">
          {t(
            heard || !list.length ? 'order.lyrics.heard' : 'order.lyrics.unheard',
          )}{#if info.edited}<br /><span class="warn">{t('order.lyrics.edited')}</span>{/if}
        </p>{/if}
      <ul>
        {#each list as c (keyOf(c))}{const k = $derived(keyOf(c)),
            open = $derived(peek === k)}
          <li>
            <div class="row">
              <button
                type="button"
                class="tx"
                aria-expanded={open}
                disabled={!c.preview}
                onclick={() => (peek = open ? null : k)}
              >
                <b class="num">
                  {c.match_score != null
                    ? t('order.lyrics.match', { n: Math.round(c.match_score * 100) })
                    : t(`editor.origin.${c.origin}`)}{#if c.now}<em>
                      {t('order.lyrics.current')}
                    </em>{/if}
                </b>
                <small class="num">
                  {#if c.match_score != null}<span>
                      {t(`editor.origin.${c.origin}`)}
                    </span>{/if}{#each about(c) as a (a)}<span>{a}</span>{/each}
                </small>
              </button>
              {#if c.now}{#if c.preview}<Button
                    variant="ghost"
                    aria-expanded={open}
                    onclick={() => (peek = open ? null : k)}
                  >
                    {t(open ? 'order.lyrics.preview_close' : 'order.lyrics.preview')}
                  </Button>{/if}
              {:else}<Button
                  variant={c === best ? 'primary' : 'soft'}
                  busy={busy === k}
                  disabled={!!busy || !!job}
                  onclick={() => use(c)}
                >
                  {t('order.lyrics.use')}
                </Button>{/if}
            </div>
            {#if open}<div class="pre" transition:slide={{ duration: 180 }}>
                {#if c.title}<p class="dim">
                    {[c.title, c.artist].filter(Boolean).join(t('common.sep.comma'))}
                  </p>{/if}
                <p>{lines(c).join('\n')}</p>
              </div>{/if}
          </li>
        {/each}
        {#if info.review.can_transcribe && info.review.lyrics?.origin !== 'model'}<li class="row">
            <span class="tx">
              <b>{t('order.lyrics.transcribe')}</b><small>{t('order.lyrics.transcribe_h')}</small>
            </span><Button
              busy={busy === 'model'}
              disabled={!!busy || !!job}
              onclick={() =>
                apply(
                  'model',
                  { candidate: { origin: 'model', external_id: '' } },
                  t('editor.origin.model'),
                )}
            >
              {t('order.lyrics.use')}
            </Button>
          </li>{/if}
        <li class="row">
          <span class="tx">
            <b>
              {t('order.lyrics.hide')}{#if hidden}<em>{t('order.lyrics.current')}</em>{/if}
            </b><small>{t('order.lyrics.hide_h')}</small>
          </span><Button busy={busy === 'hide'} disabled={!!busy} onclick={() => hide(!hidden)}>
            {t(hidden ? 'order.lyrics.show' : 'order.lyrics.choose')}
          </Button>
        </li>
        <li>
          <div class="row">
            <span class="tx">
              <b>{t('order.lyrics.paste')}</b><small>{t('order.lyrics.paste_h')}</small>
            </span><Button
              aria-expanded={panel === 'paste'}
              disabled={!!job}
              onclick={() => toggle('paste')}
            >
              {t('order.lyrics.paste_do')}
            </Button>
          </div>
          {#if panel === 'paste'}<form
              onsubmit={(e) => {
                e.preventDefault();
                void apply('paste', { lyrics: text.trim() }, '');
              }}
            >
              <textarea
                bind:value={text}
                rows="8"
                spellcheck="false"
                placeholder={t('order.lyrics.paste_ph')}
                aria-label={t('order.lyrics.paste')}></textarea>{#if lyricsTooBig(text)}<p
                  class="warn"
                >
                  {t('editor.source.too_big')}
                </p>{/if}<Button
                variant="primary"
                type="submit"
                busy={busy === 'paste'}
                disabled={!text.trim() || lyricsTooBig(text) || !!busy}
              >
                {t('order.lyrics.use')}
              </Button>
            </form>{/if}
        </li>
        <li>
          <button
            type="button"
            class="more"
            aria-expanded={panel === 'search'}
            onclick={() => toggle('search')}
          >
            <b>{t('order.lyrics.more')}</b><ChevronDown size={20} />
          </button>
          {#if panel === 'search'}<form
              class="find"
              role="search"
              onsubmit={(e) => {
                e.preventDefault();
                void search();
              }}
            >
              <input
                type="search"
                bind:value={query}
                maxlength={200}
                enterkeyhint="search"
                autocomplete="off"
                placeholder={t('order.lyrics.more_ph')}
                aria-label={t('order.lyrics.more_ph')}
              /><Button type="submit" busy={searching} disabled={!query.trim()}>
                <Search size={18} />{t('import.go')}
              </Button>
            </form>
            <p class="dim" role="status">
              {searching
                ? t('order.lyrics.searching')
                : found && !found.length
                  ? t('order.lyrics.found_none')
                  : ''}
            </p>{/if}
        </li>
      </ul>
      <div class="act">
        {#if info.can_undo && !job}<Button variant="ghost" busy={busy === 'undo'} onclick={undo}>
            <Undo2 size={20} />{t('order.lyrics.undo')}
          </Button>{/if}{#if !stage && !session.isGuest && router.path !== `/songs/${id}/lyrics`}<a
            href="/songs/{id}/lyrics"
            onclick={() => (picker.shown = false)}
          >
            {t('order.lyrics.full')}
          </a>{/if}
      </div>
    {/if}
  </div>
</Sheet>

<style>
  .song {
    display: flex;
    align-items: center;
    gap: 16px;
  }
  .song span {
    min-width: 0;
  }
  .song b {
    display: block;
    font-size: var(--t-lg);
    line-height: 1.35;
    overflow-wrap: anywhere;
  }
  small {
    display: block;
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  .note,
  .job {
    margin: 16px 0 6px;
    color: var(--ink-2);
    font-size: var(--t-sm);
  }
  .warn {
    color: var(--warn);
    font-size: var(--t-sm);
  }
  .job p {
    color: var(--ink);
    font-weight: 700;
  }
  .job i {
    display: block;
    height: 3px;
    margin: 8px 0;
    border-radius: 2px;
    background: linear-gradient(90deg, var(--ink) calc(var(--p) * 100%), var(--fill-3) 0);
  }
  li {
    border-top: 1px solid var(--line);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 14px;
    min-height: 72px;
    padding: 10px 0;
  }
  .tx {
    flex: 1;
    min-width: 0;
    text-align: left;
  }
  .tx b {
    display: block;
    font-weight: 700;
  }
  .tx:not(:disabled):hover b {
    text-decoration: underline;
    text-underline-offset: 4px;
    text-decoration-thickness: 1px;
  }
  .tx small {
    display: flex;
    flex-wrap: wrap;
    column-gap: 12px;
  }
  em {
    display: inline-block;
    margin-left: 12px;
    font-style: normal;
    font-weight: 500;
    font-size: var(--t-sm);
    color: var(--good);
  }
  .pre {
    padding: 0 0 16px;
    font-size: var(--t-sm);
    white-space: pre-line;
  }
  .pre p + p {
    margin-top: 4px;
    line-height: 1.7;
  }
  form {
    display: grid;
    justify-items: end;
    gap: 10px;
    padding-bottom: 16px;
  }
  textarea {
    width: 100%;
    padding: 12px 14px;
    border-radius: var(--radius);
    background: var(--fill);
    border: 1px solid var(--line);
    color: inherit;
    font: inherit;
    line-height: 1.6;
    resize: vertical;
  }
  .more {
    display: flex;
    align-items: center;
    justify-content: space-between;
    width: 100%;
    min-height: 60px;
    text-align: left;
  }
  .more :global(svg) {
    transition: rotate 0.2s;
  }
  .more[aria-expanded='true'] :global(svg) {
    rotate: 180deg;
  }
  .find {
    display: flex;
    align-items: center;
    padding-bottom: 8px;
  }
  .find input {
    flex: 1;
    min-width: 0;
    height: var(--ctl);
    padding: 0 16px;
    border-radius: 99px;
    background: var(--fill-2);
    border: 0;
    font-size: var(--t);
  }
  .dim:not(:empty) {
    padding-bottom: 8px;
    font-size: var(--t-sm);
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 14px;
    margin: 16px 0 0;
  }
  .act :global(.ghost) {
    margin-left: -20px;
  }
  .act a {
    color: var(--ink-2);
    font-size: var(--t-sm);
    text-decoration: underline;
    text-underline-offset: 3px;
    min-height: 44px;
    display: inline-flex;
    align-items: center;
  }
</style>
