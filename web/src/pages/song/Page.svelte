<script lang="ts">
  import {
    BookmarkPlus,
    Ellipsis,
    ExternalLink,
    FileDown,
    FileText,
    Heart,
    MicVocal,
    Package,
    Pencil,
    RefreshCw,
    Target,
    Trash2,
    UsersRound,
  } from '@lucide/svelte';
  import { askAdd } from '@/app/queue/ask.svelte';
  import { listen } from '@/app/queue/sound.svelte';
  import { go } from '@/app/router.svelte';
  import {
    api,
    ApiFail,
    BASE,
    fileUrl,
    get,
    type ErrorCode,
    type ImportJob,
    type Performance,
    type Song,
    type VocalRange,
  } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { canQueue } from '@/lib/playlists';
  import LastKey from '@/lib/songs/LastKey.svelte';
  import { suggestKey } from '@/lib/state/keyfit';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Export from '@/pages/playlists/Export.svelte';
  import AddToPlaylist from '@/lib/ui/AddToPlaylist.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Empty from '@/lib/ui/Empty.svelte';
  import { ago, clock, keyText, noteName } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Rank from '@/lib/ui/Rank.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import Stepper from '@/lib/ui/Stepper.svelte';
  import { addSong } from '../remote/add';
  import { trust } from './editor/words';
  import AddButton from '../remote/AddButton.svelte';
  import Reprocess from './Reprocess.svelte';
  import { canKeep } from '../import/allowed';
  import { jobLine } from '../import/line';
  import WrongLyrics from './WrongLyrics.svelte';
  import Listen from '../songs/Listen.svelte';
  import Duet from './Duet.svelte';
  import DuetModel from '@/lib/ui/DuetModel.svelte';

  let { params }: { params: Record<string, string> } = $props();
  let song = $state.raw<Song | null>(null),
    error = $state<ErrorCode | null>(null),
    mine = $state.raw<Performance[]>([]),
    range = $state.raw<VocalRange | null>(null),
    job = $state.raw<ImportJob | null>(null),
    key = $state(0);
  let more = $state(false),
    redo = $state(false),
    remove = $state(false),
    exporting = $state(false),
    packing = $state(false),
    listing = $state(false),
    upgrading = $state(false),
    pairing = $state(false),
    busy = $state(false),
    editing = $state(false),
    form = $state({ title: '', artist: '', tags: '' });
  const FORMATS = ['lrc', 'elrc', 'ttml', 'ass', 'srt', 'ultrastar'] as const,
    READY = ['stems', 'lyrics', 'timing', 'melody', 'video'] as const;
  const ACTIVE = [
      'queued',
      'running',
      'waiting_for_gpu',
      'waiting_for_host',
      'waiting_for_models',
      'downloading_model',
    ],
    simple = $derived(song?.mode === 'simple');
  const member = $derived(!!session.me && !session.isGuest && !song?.away),
    canDelete = $derived(
      (session.isOwner && !song?.away) || (member && song?.added_by === session.me?.profile.id),
    ),
    fav = $derived(song ? session.isFavorite(song.id) : false);
  const best = $derived(
      mine.reduce<Performance | null>(
        (b, p) => (p.score && p.score.total > (b?.score?.total ?? -1) ? p : b),
        null,
      ),
    ),
    fit = $derived(suggestKey(song?.range, range));
  const facts = $derived(
    song
      ? [
          t(`common.lang.${song.lang}`),
          clock(song.duration_ms),
          song.bpm ? `${Math.round(song.bpm)} BPM` : '',
          song.musical_key ?? '',
          song.difficulty ? `${t('songs.difficulty')} ${song.difficulty.toFixed(1)}` : '',
        ].filter(Boolean)
      : [],
  );
  const LO = 36,
    HI = 88,
    pct = (m: number) => `${Math.max(0, Math.min(100, ((m - LO) / (HI - LO)) * 100))}%`;
  const link = $derived(/^https?:\/\//.test(song?.source.url ?? '') ? song!.source.url! : null);

  async function load(id: string) {
    error = null;
    try {
      const s = await api.song(id);
      if (params.id !== id) return;
      if (!s) {
        error = 'not_found';
        return;
      }
      song = s;
    } catch (e) {
      error = e instanceof ApiFail ? e.code : 'internal';
      return;
    }
    const me = session.me?.profile.id;
    if (me) {
      api
        .performances(me)
        .then((l) => {
          if (params.id === id)
            mine = l.filter((p) => p.song_id === id).sort((a, b) => b.sung_at - a.sung_at);
        })
        .catch(() => {});
      api
        .stats(me)
        .then((s) => {
          range = s.range ?? null;
        })
        .catch(() => {});
    }
    api
      .imports()
      .then((l) => {
        if (params.id !== id) return;
        const own = l.filter((j) => j.song_id === id);
        job = own.find((j) => ACTIVE.includes(j.state)) ?? null;
      })
      .catch(() => {});
  }
  $effect(() => {
    const id = params.id;
    song = null;
    mine = [];
    job = null;
    editing = false;
    key = 0;
    void load(id);
  });
  // Update progress while processing, and reload when done.
  $effect(() => {
    const j = job;
    if (!j) return;
    const timer = setTimeout(async () => {
      try {
        const n = await get<ImportJob>(`/imports/${j.id}`);
        if (['done', 'failed', 'cancelled'].includes(n.state)) {
          job = null;
          if (n.state === 'failed') toast(t(`error.${n.error?.code ?? 'internal'}`), 'bad');
          void load(params.id);
        } else job = n;
      } catch {
        job = { ...j };
      }
    }, 1500);
    return () => clearTimeout(timer);
  });

  function add(next = false) {
    const s = song,
      opts = { next, key };
    if (s && canQueue(s)) askAdd.want(s, opts, (who) => addSong(s, { ...opts, ...who }));
  }
  function practice() {
    if (!song) return;
    const s = song,
      to = `/stage?song=${encodeURIComponent(s.id)}&practice=1`;
    listen.gate({ song: { id: s.id, title: s.title }, key, to }, () => {
      room.enqueue(s, { next: true, key });
      go(to);
    });
  }
  function edit() {
    if (!song) return;
    form = { title: song.title, artist: song.artist, tags: song.tags.join(t('common.sep.and')) };
    editing = true;
    more = false;
    requestAnimationFrame(() => document.getElementById('f-title')?.focus());
  }
  async function save() {
    if (!song || !form.title.trim()) return;
    busy = true;
    try {
      song = await api.patchSong(song.id, {
        title: form.title.trim(),
        artist: form.artist.trim(),
        tags: [
          ...new Set(
            form.tags
              .split(/[,，、]/)
              .map((x) => x.trim())
              .filter(Boolean),
          ),
        ],
      });
      editing = false;
    } catch (x) {
      fail(x);
    }
    busy = false;
  }
  async function keep() {
    if (!song) return;
    busy = true;
    try {
      song = await api.patchSong(song.id, { temporary: false });
      toast(t('import.kept', { title: song.title }));
    } catch (x) {
      fail(x);
    }
    busy = false;
  }
  /** Add separation, recognition and pitch to a simple mode song. */
  async function upgrade() {
    if (!song) return;
    busy = true;
    try {
      job = await api.reprocess(song.id, ['separate', 'transcribe', 'verify', 'align', 'melody']);
      upgrading = false;
      toast(t('editor.info.redo.started'), 'info', {
        label: t('editor.info.redo.view'),
        run: () => go('/import'),
      });
    } catch (x) {
      fail(x);
    }
    busy = false;
  }
  async function redoDuet() {
    if (!song) return;
    busy = true;
    try {
      job = await api.reprocess(song.id, ['align', 'melody']);
      toast(t('editor.info.redo.started'));
    } catch (x) {
      fail(x);
    }
    busy = false;
  }
  async function del() {
    if (!song) return;
    busy = true;
    try {
      await api.deleteSong(song.id);
      toast(t('editor.info.deleted', { title: song.title }));
      go('/', true);
    } catch (x) {
      fail(x);
    }
    busy = false;
  }
  const fail = (e: unknown) =>
    toast(t(`error.${e instanceof ApiFail ? e.code : 'internal'}`), 'bad');
</script>

<svelte:head><title>{song?.title ?? t('editor.info.about')}</title></svelte:head>
{#if error}<Empty title={t('editor.info.load_failed')} hint={t(`error.${error}`)}>
    {#if error !== 'not_found'}<Button onclick={() => load(params.id)}>
        {t('common.retry')}
      </Button>{/if}<Button href="/">{t('common.go_songs')}</Button>
  </Empty>
{:else if song}
  <div
    class="bg"
    style:background-image={song.cover ? `url("${fileUrl(song.id, song.cover.path)}")` : ''}
    style:background-color={song.color ?? '#141418'}
  ></div>
  <div class="shade"></div>
  <main>
    <section class="hero">
      {#if editing}
        <form
          onsubmit={(e) => {
            e.preventDefault();
            void save();
          }}
        >
          <label>
            {t('editor.info.field.title')}<input
              id="f-title"
              class="big"
              bind:value={form.title}
              maxlength="300"
              required
              aria-invalid={!form.title.trim()}
              autocomplete="off"
            />
          </label>{#if !form.title.trim()}<small class="bad" role="alert">
              {t('editor.info.title_required')}
            </small>{/if}
          <label>
            {t('editor.info.field.artist')}<input
              bind:value={form.artist}
              maxlength="300"
              autocomplete="off"
            />
          </label>
          <label>
            {t('editor.info.field.tags')}<input
              bind:value={form.tags}
              placeholder={t('editor.info.field.tags_hint')}
              autocomplete="off"
            />
          </label>
          <div class="act">
            <Button variant="primary" type="submit" {busy} disabled={!form.title.trim()}>
              {t('common.save')}
            </Button><Button variant="ghost" onclick={() => (editing = false)}>
              {t('common.cancel')}
            </Button>
          </div>
          <div class="wrong">
            <p class="dim sm">{t('editor.wrong.lead')}</p>
            <WrongLyrics {song} />
          </div>
        </form>
      {:else}
        <h1>{song.title}</h1>
        <p class="artist">{song.artist}</p>
        <p class="facts num">
          {#each facts as f (f)}<span>{f}</span>{/each}
        </p>
        {#if song.tags.length}<p class="facts">
            {#each song.tags as x (x)}<span># {x}</span>{/each}
          </p>{/if}
        {#if song.away}<div class="note"><p>{t('songs.away')}</p></div>{/if}
        {#if song.temporary}<div class="note">
            <p>{t('editor.info.once')}</p>
            {#if member && canKeep()}<Button {busy} onclick={keep}>{t('import.keep')}</Button>{/if}
          </div>{/if}
        <div class="key">
          <Stepper
            bind:value={key}
            min={-6}
            max={6}
            label={t('common.key')}
            format={keyText}
          /><LastKey
            last={mine[0]?.key}
            bind:key
          />{#if simple}<!-- No vocal range data -->{:else if fit === null}<span class="dim">
              {t('songs.key_unknown')}
            </span>{:else if fit === 0}<span class="dim">{t('songs.key_ok')}</span>{:else}<Button
              pressed={key === fit}
              onclick={() => (key = key === fit ? 0 : fit!)}
            >
              {t('songs.key_fit', { key: keyText(fit) })}
            </Button>{/if}
        </div>
        <div class="act">
          <AddButton disabled={!canQueue(song)} onclick={() => add()} /><Button
            disabled={!canQueue(song)}
            onclick={() => add(true)}
          >
            {t('songs.add_next')}
          </Button>{#if !simple && song.readiness.lyrics}<Button
              disabled={!canQueue(song)}
              onclick={practice}
            >
              <Target size={20} />{t('editor.info.practice')}
            </Button>{/if}
          <span class="rest">
            {#if member}<Button href="/songs/{song.id}/edit">
                <Pencil size={20} />{t('common.edit')}
              </Button>{/if}
            {#if session.me}<IconButton
                label={fav ? t('songs.unfavorite') : t('songs.favorite')}
                pressed={fav}
                onclick={() => session.toggleFavorite(song!.id).catch(fail)}
              >
                <Heart fill={fav ? 'currentColor' : 'none'} />
              </IconButton>{/if}
            <IconButton label={t('common.more')} onclick={() => (more = true)}>
              <Ellipsis />
            </IconButton>
          </span>
        </div>
      {/if}
    </section>
    <div class="info">
      {#if song.readiness.playable && !song.away}<section>
          <h2>{t('songs.listen.title')}</h2>
          <Listen {song} {key} />
        </section>{/if}
      {#if !simple}<section>
          <h2>{t('editor.info.scores')}</h2>
          {#if best?.score}<a class="best" href="/results/{best.id}">
              <Rank rank={best.score.rank} size={44} /><span class="num">
                <b>{best.score.total.toFixed(2)}</b><small>{t('editor.info.best')}</small>
              </span>
            </a>
            {#if mine.length > 1}<h3>{t('editor.info.recent')}</h3>
              <ol>
                {#each mine.slice(0, 5) as p (p.id)}<li>
                    <a href="/results/{p.id}">
                      <span>{ago(p.sung_at)}</span><small class="num">
                        {p.key ? t('queue.key_tag', { k: keyText(p.key) }) : keyText(0)}
                      </small>{#if p.score}<b class="num">{p.score.total.toFixed(2)}</b><Rank
                          rank={p.score.rank}
                          size={18}
                        />{:else}<b>—</b><span></span>{/if}
                    </a>
                  </li>{/each}
              </ol>{/if}
          {:else}<p class="dim">{t('editor.info.no_scores')}</p>{/if}
          <p class="more"><a href="/songs/{song.id}/ranking">{t('editor.info.ranking')}</a></p>
        </section>{/if}
      {#if song.range}
        <section>
          <h2>{t('editor.info.range')}</h2>
          <div class="track" aria-hidden="true">
            <i
              class="full"
              style:left={pct(song.range.low + key)}
              style:right="calc(100% - {pct(song.range.high + key)})"
            ></i>{#if range}<i
                class="me"
                style:left={pct(range.p10)}
                style:right="calc(100% - {pct(range.p90)})"
              ></i>{/if}<i
              class="it"
              style:left={pct(song.range.p10 + key)}
              style:right="calc(100% - {pct(song.range.p90 + key)})"
            ></i>
          </div>
          <p class="leg">
            <span>
              <u class="it"></u>{t('songs.range')}
              {noteName(song.range.p10 + key)}–{noteName(song.range.p90 + key)}
            </span>{#if range}<span>
                <u class="me"></u>{t('songs.your_range')}
                {noteName(range.p10)}–{noteName(range.p90)}
              </span>{/if}
          </p>
          <p class="dim sm">
            {t('editor.info.full_range', {
              low: noteName(song.range.low + key),
              high: noteName(song.range.high + key),
            })}
          </p>
        </section>
      {/if}
      <section>
        <h2>{t('editor.info.state')}</h2>
        {#if job}<p class="job" role="status">
            {jobLine(job)}<i style:--p={job.progress}></i>
          </p>{/if}
        {#if simple}<p class="mode"><b>{t('import.simple')}</b>{t('import.simple_hint')}</p>
          {#if member && !job}<p class="up">
              <Button onclick={() => (upgrading = true)}>{t('editor.info.upgrade')}</Button>
            </p>{/if}{/if}
        {#if song.quality.conflicts && member && !simple}<p class="warn">
            <span>{t('editor.info.conflicts', { n: song.quality.conflicts })}</span><a
              href="/songs/{song.id}/edit"
            >
              {t('editor.info.resolve')}
            </a>
          </p>{/if}
        {#if song.duet_model && member && !simple && !job}<div class="two">
            <DuetModel id={song.duet_model} disabled={busy} onredo={redoDuet} />
          </div>{/if}
        <dl>
          {#each READY.filter((r) => !simple || r === 'lyrics' || r === 'video') as r (r)}{const q =
              $derived(
                simple
                  ? null
                  : r === 'lyrics' || r === 'timing' || r === 'melody'
                    ? trust(song.quality[r])
                    : null,
              )}
            <div>
              <dt>{t(`editor.info.ready.${r}`)}</dt>
              <dd class={{ no: !song.readiness[r], low: song.readiness[r] && q === 'low' }}>
                {song.readiness[r]
                  ? q
                    ? `${t(`editor.info.trust.${r as 'lyrics' | 'timing' | 'melody'}`)}${t(`editor.info.trust.${q}`)}`
                    : t('editor.info.done')
                  : t('editor.info.missing')}
              </dd>
            </div>{/each}
          {#if simple && song.readiness.lyrics}<div>
              <dt>{t('editor.info.sync')}</dt>
              <dd>{t(song.readiness.timing ? 'editor.info.synced' : 'editor.info.static')}</dd>
            </div>{/if}
          {#if song.stems.male && song.stems.female}<div>
              <dt>{t('editor.duet.split')}</dt>
              <dd>{t('editor.info.done')}</dd>
            </div>{/if}
          {#if song.readiness.lyrics}<div>
              <dt>{t('editor.info.lyric_source')}</dt>
              <dd>{t(`editor.origin.${song.quality.origin}`)}</dd>
            </div>{/if}
        </dl>
      </section>
      {#if song.sections.length > 1}
        <section>
          <h2>{t('editor.info.sections')}</h2>
          <div class="bars" aria-hidden="true">
            {#each song.sections as s, i (i)}<i
                class={{ ch: s.kind === 'chorus' }}
                style:left="{(s.start_ms / song.duration_ms) * 100}%"
                style:width="{((s.end_ms - s.start_ms) / song.duration_ms) * 100}%"
              ></i>{/each}
          </div>
          <ul class="secs">
            {#each song.sections as s, i (i)}<li class={{ ch: s.kind === 'chorus' }}>
                {t(`editor.section.${s.kind}`)}<small class="num">{clock(s.start_ms)}</small>
              </li>{/each}
          </ul>
        </section>
      {/if}
      <section>
        <h2>{t('editor.info.about')}</h2>
        <dl>
          {#if song.album}<div>
              <dt>{t('editor.info.album')}</dt>
              <dd>{song.album}</dd>
            </div>{/if}{#if song.year}<div>
              <dt>{t('editor.info.year')}</dt>
              <dd class="num">{song.year}</dd>
            </div>{/if}
          <div>
            <dt>{t('editor.info.source')}</dt>
            <dd>
              {#if link}<a
                  href={link}
                  target="_blank"
                  rel="noreferrer noopener"
                  aria-label="{t('editor.info.open_source')}{t('common.sep.colon')}{t(
                    `editor.info.platform.${song.source.platform}`,
                  )}"
                >
                  {t(`editor.info.platform.${song.source.platform}`)}<ExternalLink size={16} />
                </a>{:else}{t(`editor.info.platform.${song.source.platform}`)}{/if}
            </dd>
          </div>
          {#if song.source.uploader}<div>
              <dt>{t('editor.info.uploader')}</dt>
              <dd>{song.source.uploader}</dd>
            </div>{/if}
          <div>
            <dt>{t('editor.info.added')}</dt>
            <dd>{ago(song.added_at)}</dd>
          </div>
          <div>
            <dt>{t('songs.sort.played')}</dt>
            <dd class="num">
              {song.play_count ? t('profile.page.times', { n: song.play_count }) : t('songs.never')}
            </dd>
          </div>
        </dl>
      </section>
    </div>
  </main>
  <Sheet bind:open={more} title={song.title} center>
    <div class="menu">
      {#if session.me}<Button
          variant="ghost"
          onclick={() => {
            more = false;
            listing = true;
          }}
        >
          <BookmarkPlus size={20} />{t('playlists.add_to')}
        </Button>{/if}
      {#if member}<Button variant="ghost" onclick={edit}>
          <Pencil size={20} />{t('editor.info.edit_meta')}
        </Button>{/if}{#if !song.away}<WrongLyrics
          {song}
          onpick={() => (more = false)}
        />{/if}{#if member}<Button
          variant="ghost"
          disabled={!!job}
          onclick={() => {
            more = false;
            if (simple) upgrading = true;
            else redo = true;
          }}
        >
          <RefreshCw size={20} />{t(simple ? 'editor.info.upgrade' : 'editor.info.reprocess')}
        </Button>{#if !simple && song.readiness.stems}<Button
            variant="ghost"
            disabled={!!job}
            onclick={() => {
              more = false;
              pairing = true;
            }}
          >
            <UsersRound size={20} />{t('editor.duet.title')}
          </Button>{/if}{/if}
      {#if !simple}<Button variant="ghost" href="/songs/{song.id}/ranking">
          <MicVocal size={20} />{t('editor.info.ranking')}
        </Button>{/if}{#if member && song.readiness.playable}<Button
          variant="ghost"
          onclick={() => {
            more = false;
            packing = true;
          }}
        >
          <Package size={20} />{t('playlists.exp.title')}
        </Button>{/if}{#if song.readiness.lyrics}<Button
          variant="ghost"
          onclick={() => {
            more = false;
            exporting = true;
          }}
        >
          <FileText size={20} />{t('editor.info.export')}
        </Button>{/if}
      {#if canDelete}<Button
          variant="danger"
          onclick={() => {
            more = false;
            remove = true;
          }}
        >
          <Trash2 size={20} />{t('editor.info.delete')}
        </Button>{/if}
    </div>
  </Sheet>
  <Duet
    bind:open={pairing}
    {song}
    onstart={(j) => {
      job = j;
      void load(params.id);
    }}
  />
  <Sheet bind:open={exporting} title={t('editor.info.export')} center>
    <ul class="menu">
      {#each FORMATS as f (f)}<li>
          <a class="dl" href="{BASE}/songs/{song.id}/export?format={f}" download>
            {t(`editor.format.${f}`)}<FileDown size={18} />
          </a>
        </li>{/each}
    </ul>
  </Sheet>
  <Sheet bind:open={remove} title={t('editor.info.delete')} center>
    <p>{t('editor.info.delete_text', { title: song.title })}</p>
    {#snippet footer()}<Button variant="ghost" onclick={() => (remove = false)}>
        {t('common.cancel')}
      </Button><Button variant="danger" {busy} onclick={del}>
        {t('editor.info.delete')}
      </Button>{/snippet}
  </Sheet>
  <Sheet bind:open={upgrading} title={t('editor.info.upgrade')} center>
    <p>{t('editor.info.upgrade_text')}</p>
    {#snippet footer()}<Button variant="ghost" onclick={() => (upgrading = false)}>
        {t('common.cancel')}
      </Button><Button variant="primary" {busy} onclick={upgrade}>
        {t('editor.info.redo.start')}
      </Button>{/snippet}
  </Sheet>
  <Export bind:open={packing} songs={[song]} />
  <AddToPlaylist bind:open={listing} songs={[song]} key={key || null} />
  <Reprocess bind:open={redo} {song} onstart={(j) => (job = j)} />
{:else}<div class="wait" role="status">{t('common.loading')}</div>{/if}

<style>
  .two {
    margin: 4px 0 18px;
  }
  .bg {
    position: fixed;
    inset: 0;
    background-size: cover;
    background-position: center;
    animation: show 0.5s var(--ease);
  }
  @keyframes show {
    from {
      opacity: 0;
      transform: scale(1.04);
    }
  }
  @keyframes fade {
    from {
      opacity: 0;
    }
  }
  .shade {
    position: fixed;
    inset: 0;
    background:
      linear-gradient(90deg, rgb(6 6 7 / 0.6), rgb(6 6 7 / 0.3) 40%, rgb(6 6 7 / 0.86) 62%),
      linear-gradient(0deg, rgb(6 6 7 / 0.8), transparent 50%);
  }
  main {
    position: relative;
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, calc(560px * var(--scale)));
    gap: 0 clamp(32px, 6vw, 120px);
    padding: calc(var(--nav-h) + 28px) var(--gut) calc(var(--bar-h) + 48px);
  }
  .hero {
    position: sticky;
    top: calc(var(--nav-h) + 28px);
    align-self: start;
    min-height: calc(100dvh - var(--nav-h) - var(--bar-h) - 76px);
    display: grid;
    align-content: end;
    text-shadow: 0 1px 18px rgb(0 0 0 / 0.5);
  }
  h1 {
    font-size: clamp(30px, calc(4.4vw * var(--scale)), calc(72px * var(--scale)));
    line-height: 1.12;
    letter-spacing: -0.02em;
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 4;
    line-clamp: 4;
    -webkit-box-orient: vertical;
    overflow: hidden;
    padding-bottom: 0.06em;
  }
  .artist {
    font-size: calc(22px * var(--scale));
    font-weight: 700;
    margin-top: 10px;
    overflow-wrap: anywhere;
  }
  .facts {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 20px;
    margin-top: 12px;
    color: var(--ink-2);
  }
  .key {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 16px;
    margin-top: 30px;
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    margin-top: 16px;
  }
  .rest {
    display: inline-flex;
    align-items: center;
    gap: inherit;
  }
  .wrong {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 8px;
  }
  form {
    display: grid;
    gap: 14px;
    max-width: 560px;
    text-shadow: none;
  }
  form label {
    display: grid;
    gap: 6px;
    font-weight: 700;
  }
  input {
    min-height: 48px;
    padding: 0 16px;
    border: 1px solid var(--fill-3);
    border-radius: 12px;
    background: rgb(6 6 7 / 0.55);
    font-weight: 500;
  }
  input:focus {
    outline: 0;
    border-color: #fff;
  }
  input::placeholder {
    color: var(--ink-3);
  }
  .big {
    font-size: calc(26px * var(--scale));
    font-weight: 900;
    min-height: 60px;
  }
  .bad {
    color: var(--bad);
  }
  .info section + section {
    margin-top: 30px;
    padding-top: 26px;
    border-top: 1px solid var(--line);
  }
  h2 {
    margin-bottom: 12px;
  }
  h3 {
    font-size: var(--t-sm);
    margin: 18px 0 2px;
    color: var(--ink-2);
  }
  small,
  .sm {
    font-size: var(--t-xs);
    color: var(--ink-2);
    font-weight: 500;
  }
  .best {
    display: inline-flex;
    align-items: center;
    gap: 18px;
  }
  .best b {
    display: block;
    font-size: 28px;
    font-weight: 900;
    line-height: 1.1;
  }
  .best small {
    display: block;
  }
  ol a {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto 64px 44px;
    align-items: center;
    gap: 14px;
    min-height: 44px;
  }
  ol b {
    text-align: right;
  }
  ol a > :global(b:last-child) {
    text-align: right;
  }
  ol a:hover,
  .more a:hover {
    text-decoration: underline;
    text-underline-offset: 4px;
  }
  .more {
    margin-top: 8px;
    font-weight: 700;
  }
  .more a,
  .warn a {
    display: inline-flex;
    align-items: center;
    min-height: 44px;
  }
  .track {
    position: relative;
    height: 22px;
  }
  .track::before {
    content: '';
    position: absolute;
    inset: 10px 0 auto;
    height: 2px;
    background: var(--line);
  }
  .track i {
    position: absolute;
    border-radius: 3px;
    transition:
      left 0.25s var(--ease),
      right 0.25s var(--ease);
  }
  i.full {
    top: 10px;
    height: 2px;
    background: var(--ink-3);
  }
  i.it {
    top: 5px;
    height: 5px;
    background: var(--ink);
  }
  i.me {
    top: 13px;
    height: 5px;
    background: var(--b);
  }
  .leg {
    display: flex;
    flex-wrap: wrap;
    gap: 2px 22px;
    font-size: var(--t-sm);
    margin: 8px 0 2px;
  }
  .leg span {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  u {
    width: 12px;
    height: 4px;
    border-radius: 2px;
  }
  u.it {
    background: var(--ink);
  }
  u.me {
    background: var(--b);
  }
  dl div {
    display: flex;
    justify-content: space-between;
    gap: 24px;
    padding: 7px 0;
  }
  dt {
    color: var(--ink-2);
    flex: none;
  }
  dd {
    font-weight: 700;
    text-align: right;
    overflow-wrap: anywhere;
  }
  dd a {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    text-decoration: underline;
    text-underline-offset: 4px;
  }
  .no {
    color: var(--ink-3);
    font-weight: 500;
  }
  .low,
  .warn {
    color: var(--warn);
  }
  .warn {
    display: flex;
    justify-content: space-between;
    align-items: center;
    font-weight: 700;
  }
  .warn a {
    text-decoration: underline;
    text-underline-offset: 4px;
    color: var(--ink);
  }
  .note {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 14px;
    margin-top: 22px;
  }
  .note p {
    font-weight: 700;
  }
  .mode {
    color: var(--ink-2);
  }
  .mode b {
    display: block;
    color: var(--ink);
  }
  .up {
    margin: 12px 0 10px;
  }
  .job {
    font-weight: 700;
    margin-bottom: 10px;
  }
  .job i {
    display: block;
    height: 4px;
    margin-top: 8px;
    border-radius: 2px;
    background: linear-gradient(90deg, var(--ink) calc(var(--p) * 100%), var(--fill-3) 0);
  }
  .bars {
    position: relative;
    height: 10px;
  }
  .bars i {
    position: absolute;
    top: 0;
    bottom: 0;
    border-right: 2px solid #0b0b0d;
    background: var(--fill-3);
    border-radius: 3px;
  }
  .bars .ch {
    background: var(--ink);
  }
  .secs {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 22px;
    margin-top: 12px;
  }
  .secs li {
    color: var(--ink-2);
  }
  .secs .ch {
    color: var(--ink);
    font-weight: 700;
  }
  .secs small {
    margin-left: 8px;
  }
  .menu {
    display: grid;
    justify-items: start;
    gap: 2px;
  }
  .dl {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 46px;
    font-weight: 700;
  }
  .dl:hover {
    text-decoration: underline;
    text-underline-offset: 4px;
  }
  .wait {
    display: grid;
    place-items: center;
    min-height: 80vh;
    color: var(--ink-2);
  }
  @media (max-width: 1023px) {
    main {
      grid-template-columns: minmax(0, 1fr);
    }
    .hero {
      position: static;
      min-height: 62vh;
      margin-bottom: 40px;
    }
    .shade {
      background: linear-gradient(0deg, rgb(6 6 7 / 0.92) 30%, rgb(6 6 7 / 0.25));
    }
  }
  @media (max-width: 759px) {
    main {
      padding: 0 var(--gut) calc(var(--bar-h) + 130px + env(safe-area-inset-bottom));
    }
    .bg {
      position: absolute;
      inset: 0 0 auto;
      height: 58vh;
      animation-name: fade;
      -webkit-mask: linear-gradient(#000 40%, transparent);
      mask: linear-gradient(#000 40%, transparent);
    }
    .shade {
      display: none;
    }
    .hero {
      min-height: 66vh;
    }
    .act {
      gap: 8px;
    }
  }
</style>
