<script lang="ts">
  import { Play, Search, Square } from '@lucide/svelte';
  import { onDestroy, tick } from 'svelte';
  import { fileUrl, type Lang, type LyricCandidate } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import { quiet } from '@/lib/state/where.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import DuetModel from '@/lib/ui/DuetModel.svelte';
  import { bytes, clock } from '@/lib/ui/format';
  import { session } from '@/lib/state/session.svelte';
  import { LYRICS_MAX, lyricsTooBig } from '@/lib/ui/lyrics';
  import Confirm from '../settings/Confirm.svelte';
  import Choose from '../settings/Pick.svelte';
  import { previewer } from '../songs/preview.svelte';
  import { sniff } from '../song/editor/words';
  import {
    bodyOf,
    doubtsOn,
    editOf,
    firstLines,
    firstTime,
    inLibrary,
    langUnsure,
    namesOf,
    needsArtist,
    relyriced,
    renamed,
    search,
    sendable,
    type Subject,
  } from './confirm.svelte';
  import { readText } from './files';
  import { listening } from './listening.svelte';
  import { LANGS } from './parse';
  /**
   * Check one song. `fix`: the song is already in the library; apply when done. `edited`: edited by
   * hand; `listed`: listed for review.
   */
  let {
    job,
    onsend,
    ondrop,
    fix,
  }: {
    job: Subject;
    onsend: () => Promise<unknown>;
    /** Do not add to the library */
    ondrop?: () => void;
    fix?: { edited: boolean; listed: boolean };
  } = $props();
  const id = $props.id(),
    r = $derived(job.review!),
    e = $derived(editOf(job.id)),
    title = $derived(e.title ?? r.title),
    artist = $derived(e.artist ?? r.artist);
  let bad = $state(false),
    ask = $state(false),
    tooBig = $state(false),
    file = $state<HTMLInputElement>(),
    box = $state<HTMLElement>();

  const nameless = $derived(!r.title.trim() && !!r.file_name),
    changed = $derived(Object.keys(bodyOf(r, e)).length > 0);
  type Shown = Pick<
    LyricCandidate,
    | 'origin'
    | 'external_id'
    | 'title'
    | 'artist'
    | 'duration_ms'
    | 'has_line_sync'
    | 'has_word_sync'
    | 'preview'
  >;
  const now = $derived<Shown | null>(e.text.trim() ? null : (e.candidate ?? r.lyrics ?? null)),
    heard = $derived(e.candidate?.origin === 'model' && !e.candidate.external_id);
  const kind = $derived(sniff(e.text)),
    lines = $derived(
      e.text.trim()
        ? kind === 'plain' || kind === 'lrc' || kind === 'elrc'
          ? firstLines(e.text)
          : []
        : now
          ? firstLines(now.preview)
          : [],
    ),
    key = (c: Pick<Shown, 'origin' | 'external_id'>) => `${c.origin}:${c.external_id}`;
  const sync = (c: Shown) =>
    t(
      c.has_word_sync
        ? 'editor.sync.word'
        : c.has_line_sync
          ? 'editor.sync.line'
          : 'editor.sync.none',
    );
  /** Explain only when the difference is 2 seconds or more. */
  const gap = (c: Shown) => {
    const s =
      c.duration_ms && r.duration_ms ? Math.round((c.duration_ms - r.duration_ms) / 1000) : 0;
    return Math.abs(s) < 2
      ? ''
      : t(s > 0 ? 'editor.source.longer' : 'editor.source.shorter', { n: Math.abs(s) });
  };
  const about = (c: Shown) =>
    [t(`editor.origin.${c.origin}`), sync(c), c.duration_ms ? clock(c.duration_ms) : '']
      .filter(Boolean)
      .join(t('common.sep.comma'));
  /**
   * Before searching, list the current one and the others found; after searching, list only the
   * results.
   */
  const options = $derived<Shown[]>([
    ...new Map(
      (e.found
        ? e.found.candidates
        : [...(r.lyrics?.external_id ? [r.lyrics] : []), ...r.others]
      ).map((c: Shown) => [key(c), c]),
    ).values(),
  ]);
  const guesses = $derived(
    r.doubts.includes('title_unsure') || r.doubts.includes('artist_unsure')
      ? [
          ...new Map(
            r.guesses
              .filter((g) => g.title && (g.title !== title || g.artist !== artist))
              .map((g) => [`${g.title}\n${g.artist}`, g]),
          ).values(),
        ].slice(0, 3)
      : [],
  );
  const again = $derived(renamed(r, e) && namesOf(r, e) !== e.names && !!title.trim()),
    panel = $derived(e.panel ?? (r.lyrics || e.candidate || e.text.trim() ? null : 'search'));

  /**
   * Simple mode does not transcribe. When another compute host does the processing, whether this
   * computer has a model does not matter.
   */
  const lang = $derived(e.lang ?? r.lang),
    listens = $derived(job.mode === 'full'),
    need = $derived(job.host ? [] : listening.need(lang)),
    byModel = $derived(heard || (!e.text.trim() && now?.origin === 'model'));
  $effect(() => {
    if (panel === 'search' && listens && !job.host) void listening.look(lang);
  });
  function use(c: Shown) {
    e.text = '';
    e.candidate = r.lyrics && key(c) === key(r.lyrics) ? null : (c as LyricCandidate);
    e.panel = null;
    void back();
  }
  const model = () =>
    use({
      origin: 'model',
      external_id: '',
      title,
      artist,
      duration_ms: null,
      has_line_sync: false,
      has_word_sync: false,
      preview: '',
    });
  /**
   * After choosing lyrics, return to the lyrics preview so the next key press can preview or
   * confirm.
   */
  async function back() {
    await tick();
    const at = box?.querySelector<HTMLElement>('.ly');
    at?.scrollIntoView({ block: 'nearest' });
    (
      at?.querySelector<HTMLElement>('button') ??
      box?.querySelector<HTMLElement>('button[type=submit]')
    )?.focus({ preventScroll: true });
  }
  async function toggle(p: 'search' | 'paste') {
    e.panel = panel === p ? null : p;
    await tick();
    const el = box?.querySelector<HTMLElement>(p === 'search' ? 'input[type=search]' : 'textarea');
    el?.focus({ preventScroll: true });
    el?.scrollIntoView({
      block: 'center',
      behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth',
    });
  }
  /** Holding Enter does not keep confirming the following songs. */
  const once = (x: KeyboardEvent) => {
    if (x.key === 'Enter' && x.repeat) x.preventDefault();
  };
  const can = $derived(sendable(r, e) && (!fix || changed || fix.listed)),
    send = (x: SubmitEvent) => {
      x.preventDefault();
      if (can && !e.busy) void onsend();
    };

  // ---- Preview ----
  let audio: HTMLAudioElement | null = null,
    playing = $state(false);
  /** When the current lyrics have no timing, use the first line of the original ones. */
  const from = $derived(firstTime(e.text) ?? r.lyrics?.first_line_ms ?? r.first_voice_ms ?? null);
  function stop() {
    quiet.done(stop);
    audio?.pause();
    audio?.removeAttribute('src');
    audio = null;
    playing = false;
  }
  function play() {
    if (playing) {
      stop();
      return;
    }
    if (!job.song_id || !r.original || !quiet.ask(stop)) return;
    const el = (audio = new Audio()),
      at = Math.max(0, (from ?? 0) - 1500) / 1000;
    playing = true;
    el.volume = previewer.volume;
    el.src = `${fileUrl(job.song_id, r.original)}#t=${at}`;
    el.addEventListener(
      'loadedmetadata',
      () => {
        if (Math.abs(el.currentTime - at) > 1) el.currentTime = at;
      },
      { once: true },
    );
    el.addEventListener('ended', () => {
      if (audio === el) stop();
    });
    el.play().catch((x: Error) => {
      if (audio !== el) return;
      stop();
      if (x.name !== 'AbortError') toast(t('import.review.no_audio'), 'bad');
    });
  }
  onDestroy(stop);
</script>

{#snippet warn(f: 'title' | 'artist' | 'lyrics')}{const l = $derived(
    doubtsOn(r, e, f),
  )}{#if l.length}<p class="warn" id="{id}-{f}">
      {l.map((d) => t(`import.review.doubt.${d}`)).join(t('common.sep.comma'))}
    </p>{/if}{/snippet}
<div class="song" bind:this={box} aria-busy={e.busy}>
  <div class="pic">
    {#if job.thumbnail && !bad}<img
        src={job.thumbnail}
        alt=""
        referrerpolicy="no-referrer"
        onerror={() => (bad = true)}
      />{:else}<b aria-hidden="true">{[...title][0] ?? ''}</b>{/if}
  </div>
  <div class="main">
    <form id="{id}-form" onsubmit={send}>
      <label>
        <span>{t('import.form.title')}</span><input
          name="title"
          onkeydown={once}
          value={title}
          oninput={(x) => (e.title = x.currentTarget.value)}
          disabled={e.busy}
          maxlength={300}
          autocomplete="off"
          aria-invalid={!title.trim()}
          aria-describedby="{id}-title"
        />
      </label>{#if !title.trim()}<p
          class="warn"
          id="{id}-title"
          role={e.title === null ? undefined : 'alert'}
        >
          {t(nameless ? 'import.review.no_info' : 'import.review.need_title')}
        </p>{:else}{@render warn('title')}{/if}{#if nameless}<p class="dim cut">
          {t('import.review.file', { name: r.file_name! })}
        </p>{/if}
      <label>
        <span>{t('import.form.artist')}</span><input
          name="artist"
          onkeydown={once}
          value={artist}
          oninput={(x) => {
            e.artist = x.currentTarget.value;
            e.unknown = false;
          }}
          disabled={e.busy}
          maxlength={300}
          autocomplete="off"
          placeholder={e.unknown ? t('import.review.artist_unknown') : ''}
          aria-describedby="{id}-artist"
        />
      </label>
      {#if !artist.trim()}<div class="none">
          {#if needsArtist(r, e)}<p class="warn" id="{id}-artist">
              {t('import.review.need_artist')}
            </p>{/if}<Button pressed={e.unknown} onclick={() => (e.unknown = !e.unknown)}>
            {t('import.review.artist_unknown')}
          </Button>
        </div>{:else}{@render warn('artist')}{/if}
    </form>
    {#if guesses.length}<div class="or">
        <span>
          {t('import.review.maybe')}
        </span>{#each guesses as g (`${g.title}\n${g.artist}`)}<button
            onclick={() => {
              e.title = g.title;
              e.artist = g.artist;
              e.unknown = false;
            }}
          >
            {[g.title, g.artist].filter(Boolean).join(t('common.sep.comma'))}
          </button>{/each}
      </div>{/if}
    {#if again}<div class="in">
        <Button busy={e.searching} onclick={() => search(job, true)}>
          <Search size={18} />{t('import.review.search_names')}
        </Button>
      </div>{/if}
    <div>
      <div class="num fact mid">
        <span>{t('import.review.length')}</span>
        <div class="len">
          {r.duration_ms ? clock(r.duration_ms) : ''}<Choose
            label={t('import.form.lang')}
            value={e.lang ?? r.lang}
            options={[
              ...(r.lang === 'unknown'
                ? [
                    {
                      value: 'unknown' as Lang,
                      label: t('import.review.pick_lang'),
                      disabled: true,
                    },
                  ]
                : []),
              ...LANGS.map((l) => ({ value: l, label: t(`common.lang.${l}`) })),
            ]}
            disabled={e.busy}
            onchange={(l) => (e.lang = l)}
          />
        </div>
      </div>
      {#if langUnsure(r, e)}<p class="warn in">{t('import.review.doubt.lang_unsure')}</p>{/if}
    </div>

    <div class="ly">
      <p class="fact">
        <span>{t('import.form.lyrics')}</span><span class="num">
          {e.text.trim()
            ? t('import.review.pasted')
            : heard
              ? t('import.review.by_model')
              : now
                ? [about(now), gap(now)].filter(Boolean).join(t('common.sep.comma'))
                : t('import.review.no_lyrics')}
        </span>
      </p>
      <div class="in">
        {@render warn('lyrics')}
        {#if heard}<p class="dim">
            {t(fix ? 'editor.wrong.model_hint' : 'import.review.model_hint')}
          </p>{:else if e.text.trim() && !lines.length}<p class="dim">
            {t('editor.source.format', { name: t(`editor.format.${kind}`) })}
          </p>{:else if lines.length}<p class="pre">{lines.join('\n')}</p>{/if}
        {#if job.song_id && r.original}<Button pressed={playing} onclick={play}>
            {#if playing}<Square size={18} />{t('import.review.stop')}{:else}<Play size={18} />{t(
                from === null ? 'import.review.play' : 'import.review.play_first',
              )}{/if}
          </Button>{/if}
      </div>
    </div>

    {#if r.duet_model && !job.host && !fix}<div class="in">
        <DuetModel id={r.duet_model} />
      </div>{/if}
    {#if fix?.edited && (relyriced(e) || (e.lang && e.lang !== r.lang))}<p
        class="warn"
        role="status"
      >
        {t('editor.wrong.lose')}
      </p>{/if}
    <div class="act">
      <Button type="submit" form="{id}-form" variant="primary" busy={e.busy} disabled={!can}>
        {t(
          fix
            ? changed || !fix.listed
              ? 'editor.wrong.apply'
              : 'import.review.correct'
            : inLibrary(r)
              ? 'import.review.correct'
              : 'import.review.confirm',
        )}
      </Button><Button aria-expanded={panel === 'search'} onclick={() => toggle('search')}>
        {t('import.review.change')}
      </Button><Button
        variant="ghost"
        aria-expanded={panel === 'paste'}
        onclick={() => toggle('paste')}
      >
        {t('import.review.paste')}
      </Button>{#if ondrop && !inLibrary(r)}<Button
          variant="ghost"
          disabled={e.busy}
          onclick={() => (ask = true)}
        >
          {t('import.review.drop')}
        </Button>{/if}
    </div>

    {#if panel === 'search'}
      <form
        class="find"
        role="search"
        onsubmit={(x) => {
          x.preventDefault();
          void search(job);
        }}
      >
        <input
          type="search"
          value={e.query ?? r.query}
          oninput={(x) => (e.query = x.currentTarget.value)}
          maxlength={200}
          enterkeyhint="search"
          autocomplete="off"
          spellcheck="false"
          aria-label={t('import.review.query')}
          placeholder={t('import.review.query')}
        /><Button type="submit" busy={e.searching} disabled={!(e.query ?? r.query).trim()}>
          {t('import.go')}
        </Button>
      </form>
      <div role="status">
        {#if e.searching}<p class="dim">
            {t('import.review.searching')}
          </p>{:else if !options.length}<p>
            {t('import.review.none')}
          </p>{/if}{#if e.found?.failed.length && !e.searching}<p class="dim">
            {t('import.review.failed', {
              names: e.found.failed
                .map((f) => t(`editor.origin.${f.origin}`))
                .join(t('common.sep.and')),
            })}
          </p>{/if}
      </div>
      {#if listens || (options.length && !e.searching)}<ul>
          {#if listens}
            <li>
              <button aria-pressed={byModel} disabled={!r.can_transcribe} onclick={model}>
                <span class="hd">
                  <b>{t('import.review.transcribe')}</b>{#if byModel}<small class="sel">
                      {t('import.review.using')}
                    </small>{/if}
                </span><small>{t('import.review.transcribe_h')}</small>{#if need.length}<small
                    class="need"
                  >
                    {t('import.review.transcribe_need', {
                      names: need.map((i) => i.name).join(t('common.sep.and')),
                      size: bytes(need.reduce((n, i) => n + i.bytes, 0)),
                    })}
                  </small>{/if}
              </button>{#if !r.can_transcribe && session.isOwner}<div class="get">
                  <Button href="/settings/models?f=models">{t('import.fix.models')}</Button>
                </div>{/if}
            </li>{/if}
          {#each e.searching ? [] : options as c (key(c))}{const sel = $derived(
              !!now && key(c) === key(now),
            )}
            <li>
              <button aria-pressed={sel} onclick={() => use(c)}>
                <span class="hd">
                  <b>{c.title}</b>{#if sel}<small class="sel">
                      {t('import.review.using')}
                    </small>{/if}
                </span><small>{c.artist}</small><small class="num">
                  {[about(c), gap(c)].filter(Boolean).join(t('common.sep.comma'))}
                </small><span class="pre">{firstLines(c.preview, 3).join('\n')}</span>
              </button>
            </li>{/each}
        </ul>{/if}
    {:else if panel === 'paste'}
      <textarea
        rows="7"
        bind:value={e.text}
        disabled={e.busy}
        placeholder={t(fix ? 'editor.source.paste_hint' : 'import.review.paste_hint')}
        aria-label={t('import.review.paste')}
        spellcheck="false"></textarea>
      {#if tooBig || lyricsTooBig(e.text)}<p class="warn" role="alert">
          {t('editor.source.too_big')}
        </p>{/if}
      <div>
        <Button onclick={() => file?.click()}>{t('import.form.lyrics_file')}</Button><input
          bind:this={file}
          type="file"
          accept={fix
            ? '.lrc,.elrc,.txt,.ttml,.xml,.ass,.ssa,.srt,.yrc,.qrc,.krc'
            : '.lrc,.txt,text/plain'}
          hidden
          onchange={async (x) => {
            const el = x.currentTarget,
              f = el.files?.[0];
            tooBig = !!f && f.size > LYRICS_MAX;
            if (f && !tooBig) e.text = await readText(f);
            el.value = '';
          }}
        />
      </div>
    {/if}
  </div>
</div>
<Confirm
  bind:open={ask}
  title={t('import.review.drop_q', { title })}
  hint={t('import.review.drop_h')}
  action={t('import.review.drop')}
  onyes={() => ondrop?.()}
/>

<style>
  .song {
    --in: calc(56px * var(--scale) + 12px);
    display: grid;
    grid-template-columns: calc(200px * var(--scale)) minmax(0, 1fr);
    gap: 16px 28px;
    align-items: start;
  }
  .pic {
    display: grid;
    place-items: center;
    aspect-ratio: 16 / 9;
    border-radius: var(--radius);
    overflow: hidden;
    background: var(--fill-2);
  }
  .pic img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .pic b {
    color: var(--ink-3);
    font-size: 32px;
    font-weight: 900;
  }
  .main {
    display: grid;
    gap: 14px;
  }
  form {
    display: grid;
    gap: 8px;
  }
  label,
  .fact {
    display: grid;
    grid-template-columns: calc(var(--in) - 12px) minmax(0, 1fr);
    align-items: center;
    gap: 12px;
  }
  label span,
  .fact > span:first-child {
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  .fact {
    align-items: baseline;
  }
  .mid {
    align-items: center;
  }
  .len {
    display: flex;
    align-items: center;
    gap: 14px;
  }
  input,
  textarea {
    width: 100%;
    min-height: var(--ctl);
    padding: 0 14px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--fill);
    caret-color: var(--accent);
  }
  input:focus,
  textarea:focus {
    outline: 0;
    border-color: rgb(255 255 255 / 0.6);
  }
  ::placeholder {
    color: var(--ink-2);
  }
  input[name='title'] {
    font-size: var(--t-lg);
    font-weight: 700;
  }
  textarea {
    padding: 12px 14px;
    line-height: 1.6;
    resize: vertical;
  }
  input[aria-invalid='true'] {
    border-color: var(--warn);
  }
  .warn {
    color: var(--warn);
    font-size: var(--t-sm);
  }
  form > p,
  .none,
  .in,
  .or {
    margin-left: var(--in);
  }
  .none {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 14px;
  }
  form .dim {
    font-size: var(--t-sm);
  }
  .or {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 16px;
    font-size: var(--t-sm);
  }
  .or span {
    color: var(--ink-2);
  }
  .or button {
    min-height: var(--ctl);
    font-weight: 700;
    text-align: left;
    text-decoration: underline;
    text-decoration-color: var(--ink-3);
    text-underline-offset: 4px;
  }
  .ly {
    display: grid;
    gap: 6px;
  }
  .ly .in {
    display: grid;
    gap: 10px;
    justify-items: start;
  }
  .pre {
    white-space: pre-line;
    line-height: 1.7;
    overflow-wrap: anywhere;
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 6px;
  }
  .find {
    grid-template-columns: minmax(0, 1fr) auto;
  }
  ul {
    display: grid;
  }
  li {
    border-top: 1px solid var(--line);
  }
  li button {
    display: grid;
    gap: 2px;
    width: 100%;
    padding: 12px;
    text-align: left;
    border-radius: 10px;
  }
  li button:hover,
  li button[aria-pressed='true'] {
    background: var(--fill);
  }
  .hd {
    display: flex;
    align-items: baseline;
    gap: 12px;
  }
  li b {
    font-weight: 700;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .sel {
    color: var(--ink);
    font-weight: 700;
  }
  .need {
    color: var(--warn);
  }
  .get {
    padding: 0 12px 12px;
  }
  li button:disabled {
    cursor: default;
  }
  li button:disabled b {
    color: var(--ink-3);
  }
  li button:disabled:hover {
    background: none;
  }
  li .pre {
    margin-top: 4px;
    font-size: var(--t-sm);
    color: var(--ink-2);
    line-height: 1.6;
  }
  @media (max-width: 759px) {
    .song {
      --in: 52px;
      grid-template-columns: minmax(0, 1fr);
    }
    .pic {
      width: 144px;
    }
    .act :global(.b) {
      padding: 0 14px;
    }
    .act :global(.primary) {
      flex: 1 1 100%;
    }
  }
</style>
