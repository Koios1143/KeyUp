<script lang="ts">
  import { ChevronDown, Ellipsis, ListPlus, RotateCw, X } from '@lucide/svelte';
  import type { ErrorCode, ImportJob, StageStatus } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { bytes } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Needs from './Needs.svelte';
  import { eta } from './parse';
  import { isSimple, modelFailed } from './progress';
  import { enqueue, imports, isLive, ready } from './store.svelte';
  let { job }: { job: ImportJob } = $props();
  let open = $state(false), bad = $state(false);
  const on = $derived(isLive(job)), idle = $derived(job.state === 'queued'), can = $derived(ready(job)), at = $derived(job.stages.find((s) => s.state === 'running'));
  const simple = $derived(isSimple(job)), host = $derived(job.host ?? null), stuck = $derived(job.state === 'waiting_for_host'), once = $derived(job.temporary), steps = $derived(job.stages.filter((s) => s.state !== 'skipped')), unsure = $derived(job.state === 'done' && !!job.song_id && !simple && !!imports.doubt[job.song_id]);
  $effect(() => { if (job.state === 'done' && job.song_id && !simple) imports.check(job.song_id); });
  const count = (s: StageStatus) => (s.done != null && s.total ? t('import.count', { done: s.done, total: s.total }) : '');
  const left = $derived.by(() => { if (!on || job.state !== 'running' || !job.eta_ms) return ''; const e = eta(job.eta_ms); return t('import.eta', { t: t(`import.eta_${e.unit}`, { n: e.n }) }); });
  const needs = () => { const q = job.needs_models, size = bytes((q?.items ?? []).reduce((n, i) => n + i.bytes, 0)); return q?.lang && q.lang !== 'unknown' && q.lang !== 'other' ? t('import.need.line_lang', { lang: t(`common.lang.${q.lang}`), size }) : t('import.need.line', { size }); };
  const line = $derived(stuck ? t('import.waiting_host', { name: host ?? t('import.host') }) : job.state === 'queued' ? t('import.queued') : job.state === 'waiting_for_gpu' ? t('import.waiting_gpu') : job.state === 'waiting_for_models' ? needs() : job.state === 'downloading_model' ? t('import.model_dl') : job.state === 'cancelled' ? t('error.cancelled') : job.state === 'failed' ? t(`error.${job.error?.code ?? 'internal'}`) : job.state === 'done' ? t('import.done') : job.library_song ? t('import.fetching') : [at ? (at.stage === 'fetch' && !at.progress ? t('import.reading') : t(`import.stage.${at.stage}`)) : '', at ? count(at) : '', left].filter(Boolean).join('　'));
  const FIX: Partial<Record<ErrorCode, { text: string; href: string }>> = $derived({ source_needs_login: { text: t('import.fix.cookies'), href: '/settings/import?f=cookies' }, source_tool_outdated: { text: t('import.fix.tool'), href: '/settings/import' }, model_missing: { text: t('import.fix.models'), href: '/settings/models?f=models' }, gpu_out_of_memory: { text: t('import.fix.smaller'), href: '/settings/models?f=tier' }, disk_full: { text: t('import.fix.space'), href: '/settings/library?f=usage' }, lyrics_not_found: { text: t('import.fix.lyrics'), href: `/songs/${job.song_id}/edit` } });
  const fix = $derived(job.state === 'failed' && job.error ? FIX[job.error.code] : undefined), allowed = $derived(fix && (session.isOwner || (job.error?.code === 'lyrics_not_found' && job.song_id)) ? fix : undefined);
</script>

<li class={{ idle }}>
  <span class="pic">{#if job.thumbnail && !bad}<img src={job.thumbnail} alt="" loading="lazy" referrerpolicy="no-referrer" onerror={() => (bad = true)} />{:else}<b aria-hidden="true">{[...job.title][0] ?? ''}</b>{/if}</span>
  <div class="main">
    <b class="cut" title={job.title}>{job.title}</b>{#if job.artist || simple || once}<small class="cut">{[job.artist, once ? t('import.once_tag') : simple ? t('import.simple') : ''].filter(Boolean).join(t('common.sep.comma'))}</small>{/if}
    <p class={['num', { err: job.state === 'failed' }]} role="status">{line}</p>
    {#if on && !idle}<i class="bar" role="progressbar" aria-label={job.title} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(job.progress * 100)}><u style:transform="scaleX({job.progress})"></u></i>{/if}
    {#if host && on && !stuck}<small>{t(job.library_song ? 'import.from_library' : 'import.on_host', { name: host })}</small>{/if}{#if can && on}<small class="ok">{t('import.playable')}</small>{/if}{#if once && on}<small>{t('import.once_wait')}</small>{/if}{#if unsure}<small class="warn">{t('import.unsure')}</small>{/if}
    {#if job.needs_models && on}<Needs {job} q={job.needs_models} />{/if}
  </div>
  <div class="do">
    {#if can}<Button variant={on ? 'primary' : 'soft'} onclick={() => enqueue(job.song_id!, job.title)}><ListPlus size={20} />{t('import.add')}</Button>{/if}
    {#if stuck}{#if !simple && !job.library_song}<Button onclick={() => imports.toSimple(job)}>{t('import.to_simple')}</Button>{/if}{#if !job.library_song}<Button variant="ghost" onclick={() => imports.runHere(job)}>{t('import.run_here')}</Button>{:else}<Button onclick={() => imports.retry(job)}><RotateCw size={18} />{t('import.retry')}</Button>{/if}{/if}
    {#if once && job.state === 'done' && job.song_id}<Button variant="ghost" onclick={() => imports.keep(job)}>{t('import.keep')}</Button>{/if}
    {#if unsure}<Button href="/songs/{job.song_id}/edit">{t('import.check_lyrics')}</Button>{/if}{#if (unsure || modelFailed(job)) && !job.library_song}<Button onclick={() => imports.toSimple(job)}>{t('import.to_simple')}</Button>{/if}
    {#if allowed}<Button href={allowed.href}>{allowed.text}</Button>{/if}
    {#if job.state === 'failed' || job.state === 'cancelled'}<Button variant={allowed ? 'ghost' : 'soft'} onclick={() => imports.retry(job)}><RotateCw size={18} />{t('import.retry')}</Button>{/if}
    {#if job.state === 'done' && job.song_id && !once}<a class="more" href="/songs/{job.song_id}" aria-label="{t('import.view')}{t('common.sep.colon')}{job.title}" title={t('import.view')}><Ellipsis /></a>{/if}
    {#if on || job.state === 'failed'}<span class="x">{#if !idle}<IconButton label="{open ? t('import.hide') : t('import.details')}{t('common.sep.colon')}{job.title}" aria-expanded={open} onclick={() => (open = !open)}><ChevronDown style="transition:transform .2s;transform:rotate({open ? 180 : 0}deg)" /></IconButton>{/if}{#if on}<IconButton label="{t('import.cancel')}{t('common.sep.colon')}{job.title}" onclick={() => imports.cancel(job)}><X /></IconButton>{/if}</span>{/if}
  </div>
  {#if open && job.notes?.length}<p class="note">{job.notes.map((n) => t(`import.note.${n}`)).join('　')}</p>{/if}
  {#if open}<ol>{#each steps as s (s.stage)}<li class={s.state}><span>{t(`import.stage.${s.stage}`)}</span><span class="num">{s.state === 'running' ? count(s) || `${Math.round(s.progress * 100)}%` : t(`import.state.${s.state}`)}</span></li>{/each}</ol>{/if}
</li>

<style>
  li { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 10px 14px; padding: 16px 0; } li + :global(li) { border-top: 1px solid var(--line); }
  .idle { grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; padding: 10px 0; } .idle .do { grid-column: 3; } .idle .pic { width: calc(72px * var(--scale)); }
  .pic { width: calc(96px * var(--scale)); aspect-ratio: 16 / 9; border-radius: var(--radius); overflow: hidden; background: var(--fill-2); display: grid; place-items: center; } img { width: 100%; height: 100%; object-fit: cover; } .pic b { color: var(--ink-3); font-size: 22px; font-weight: 900; }
  .main { display: grid; gap: 2px; align-content: start; } .main b { font-weight: 700; } small, p { font-size: var(--t-xs); color: var(--ink-2); } .err { color: var(--bad); } .ok { color: var(--good); } .warn { color: var(--warn); }
  .bar { height: 4px; margin: 6px 0 4px; border-radius: 2px; background: var(--fill-2); overflow: hidden; } .bar u { display: block; height: 100%; background: var(--accent); transform-origin: 0; transition: transform .6s linear; }
  .do { grid-column: 2; display: flex; flex-wrap: wrap; align-items: center; gap: 8px; } .x { display: flex; margin-left: auto; } .more { display: grid; place-items: center; width: var(--ctl); height: var(--ctl); border-radius: 50%; } .more:hover { background: var(--fill-2); }
  .note { grid-column: 2; } ol { grid-column: 2; display: grid; } ol li { display: flex; justify-content: space-between; padding: 5px 0; border: 0 !important; font-size: var(--t-sm); color: var(--ink-3); } ol .running { color: var(--ink); font-weight: 700; } ol .done { color: var(--ink-2); } ol .failed { color: var(--bad); }
</style>
