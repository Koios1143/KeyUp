<script lang="ts">
  import { ArrowLeft, Undo2 } from '@lucide/svelte';
  import { go } from '@/app/router.svelte';
  import {
    api,
    ApiFail,
    fileUrl,
    get,
    songFix,
    type ErrorCode,
    type ImportJob,
    type Song,
    type SongFix,
  } from '@/lib/api';
  import { errorText } from '@/lib/api/error';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Empty from '@/lib/ui/Empty.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import { bodyOf, editOf, forget, type Subject } from '../import/confirm.svelte';
  import ReviewSong from '../import/ReviewSong.svelte';
  import Confirm from '../settings/Confirm.svelte';
  import WrongLyrics from './WrongLyrics.svelte';

  /**
   * The screen for fixing wrong lyrics of a song in the library, with the same content as the
   * import review. The original lyrics are still used for singing until processing finishes.
   */
  let { params }: { params: Record<string, string> } = $props();
  let song = $state.raw<Song | null>(null),
    info = $state.raw<SongFix | null>(null),
    job = $state.raw<ImportJob | null>(null),
    error = $state<ErrorCode | null>(null),
    busy = $state(false),
    ask = $state(false);
  const allowed = $derived(!!session.me && !session.isGuest && !session.isPending),
    back = $derived(`/songs/${params.id}`),
    key = (id: string) => `song:${id}`;
  const subject = $derived<Subject | null>(
    song && info
      ? {
          id: key(song.id),
          song_id: song.id,
          mode: song.mode,
          thumbnail: song.cover ? fileUrl(song.id, song.cover.path) : null,
          review: info.review,
          find: (b) => songFix.search(song!.id, b),
        }
      : null,
  );

  async function load(id: string) {
    error = null;
    try {
      const [s, i] = await Promise.all([api.song(id), songFix.read(id)]),
        j = i.job_id ? await get<ImportJob>(`/imports/${i.job_id}`).catch(() => null) : null;
      if (params.id !== id) return;
      song = s;
      info = i;
      job = j;
    } catch (e) {
      if (params.id === id) error = e instanceof ApiFail ? e.code : 'internal';
    }
  }
  $effect(() => {
    const id = params.id;
    song = null;
    info = null;
    job = null;
    if (allowed) void load(id);
    else if (session.isGuest)
      api.song(id).then(
        (s) => {
          if (params.id === id) song = s;
        },
        () => {},
      );
  });
  $effect(() => {
    const j = job;
    if (!j) return;
    const id = params.id;
    const timer = setTimeout(async () => {
      let n: ImportJob;
      try {
        n = await get<ImportJob>(`/imports/${j.id}`);
      } catch (e) {
        if (job === j) {
          if (e instanceof ApiFail && !e.retryable) {
            job = null;
            void load(id);
          } else job = { ...j };
        }
        return;
      }
      if (job !== j || params.id !== id) return;
      if (!['done', 'failed', 'cancelled'].includes(n.state)) {
        job = n;
        return;
      }
      job = null;
      if (n.state === 'done') toast(t('editor.wrong.done', { title: n.title }));
      else if (n.state === 'failed')
        toast(t('editor.wrong.failed', { why: t(`error.${n.error?.code ?? 'internal'}`) }), 'bad');
      void load(id);
    }, 1200);
    return () => clearTimeout(timer);
  });

  async function apply() {
    if (!song || !info) return;
    const id = song.id,
      e = editOf(key(id));
    e.busy = true;
    try {
      const a = await songFix.apply(id, {
        ...bodyOf(info.review, e),
        ...(info.edited ? { discard_edits: true } : {}),
      });
      forget(key(id));
      song = a.song;
      job = a.job ?? null;
      if (!a.job) toast(t('editor.wrong.applied', { title: a.song.title }));
      await load(id);
      scrollTo({ top: 0 });
    } catch (x) {
      if (x instanceof ApiFail && x.code === 'conflict') {
        toast(t('editor.wrong.newer'), 'bad');
        await load(id);
      } else toast(errorText(x), 'bad');
    }
    e.busy = false;
  }
  async function undo(discard = false) {
    if (!song) return;
    const id = song.id;
    busy = true;
    try {
      const a = await songFix.undo(id, { discard_edits: discard });
      forget(key(id));
      song = a.song;
      job = a.job ?? null;
      toast(t('editor.wrong.undone'));
      await load(id);
    } catch (x) {
      toast(
        x instanceof ApiFail && x.code === 'conflict' ? t('editor.wrong.undo_busy') : errorText(x),
        'bad',
      );
    }
    busy = false;
  }
  const status = $derived(
    !job
      ? ''
      : job.notes.includes('after_song')
        ? t('editor.wrong.after_song')
        : job.needs_models
          ? t('editor.wrong.models')
          : job.state === 'waiting_for_gpu'
            ? t('editor.source.gpu')
            : job.state === 'downloading_model' || job.state === 'waiting_for_models'
              ? t('import.model_dl')
              : job.state === 'queued'
                ? t('import.queued')
                : t('editor.wrong.working', { n: Math.round(job.progress * 100) }),
  );
</script>

<svelte:head>
  <title>{t('editor.wrong.title')}{song ? `${t('common.sep.colon')}${song.title}` : ''}</title>
</svelte:head>
{#snippet again()}<Button {busy} onclick={() => (info?.edited && !job ? (ask = true) : undo())}>
    <Undo2 size={20} />{t('editor.wrong.undo')}
  </Button>{/snippet}
<main class="page">
  <header>
    <IconButton label={t('common.back')} onclick={() => go(back)}><ArrowLeft /></IconButton>
    <h1>{t('editor.wrong.title')}</h1>
  </header>
  {#if !allowed}<Empty
      title={t(session.isPending ? 'profile.pending.title' : 'editor.need_login')}
      hint={t(session.isPending ? 'error.approval_pending' : 'editor.need_login_hint')}
    >
      {#if !session.me}<Button variant="primary" href="/login">
          {t('common.sign_in')}
        </Button>{/if}{#if song && session.isGuest}<WrongLyrics {song} variant="soft" />{/if}<Button
        variant="ghost"
        href={back}
      >
        {t('common.back')}
      </Button>
    </Empty>
  {:else if error}<Empty title={t('editor.info.load_failed')} hint={t(`error.${error}`)}>
      {#if error !== 'not_found'}<Button onclick={() => load(params.id)}>
          {t('common.retry')}
        </Button>{/if}<Button href="/">{t('common.go_songs')}</Button>
    </Empty>
  {:else if song && info && subject}
    {#if job}
      <section class="job">
        <h2>{song.title}</h2>
        <p>{song.artist}</p>
        <p class="st" role="status">{status}</p>
        <i aria-hidden="true" style:--p={job.progress}></i>
        <p class="dim">{t('editor.wrong.meanwhile')}</p>
        <div class="act">
          {#if job.needs_models}<Button variant="primary" href="/import">
              {t('editor.info.redo.view')}
            </Button>{/if}{@render again()}<Button variant="ghost" href={back}>
            {t('editor.wrong.to_song')}
          </Button>
        </div>
      </section>
    {:else}
      <p class="lead">
        {t('editor.wrong.hint')}{#if song.quality.needs_review}<br />{t('editor.wrong.check')}{/if}
      </p>
      {#if info.can_undo}<div class="act un">
          {@render again()}<span class="dim">{t('editor.wrong.can_undo')}</span>
        </div>{/if}
      <ReviewSong
        job={subject}
        onsend={apply}
        fix={{ edited: info.edited, listed: song.quality.needs_review }}
      />
    {/if}
  {:else}<p class="dim" role="status">{t('common.loading')}</p>{/if}
</main>
<Confirm
  bind:open={ask}
  title={t('editor.wrong.undo_q')}
  hint={t('editor.wrong.undo_h')}
  action={t('editor.wrong.undo')}
  onyes={() => undo(true)}
/>

<style>
  main {
    max-width: calc(1000px * var(--scale) + var(--gut) * 2);
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-left: -12px;
  }
  .lead {
    max-width: 62ch;
    margin: 8px 0 24px;
    color: var(--ink-2);
    font-size: var(--t-sm);
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 14px;
  }
  .un {
    margin: -8px 0 24px;
  }
  .un span {
    font-size: var(--t-sm);
  }
  .job {
    display: grid;
    gap: 4px;
    max-width: 620px;
    margin-top: 20px;
  }
  .job h2 {
    overflow-wrap: anywhere;
  }
  .st {
    margin-top: 20px;
    font-weight: 700;
  }
  .job i {
    height: 4px;
    margin: 6px 0;
    border-radius: 2px;
    background: linear-gradient(90deg, var(--ink) calc(var(--p) * 100%), var(--fill-3) 0);
  }
  .job .act {
    margin-top: 18px;
  }
</style>
