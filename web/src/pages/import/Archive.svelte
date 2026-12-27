<script lang="ts">
  import { ListPlus, X } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import { bytes } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import Choice from '../settings/Choice.svelte';
  import Check from './Check.svelte';
  import { span, eta } from './parse';
  import { enqueue, imports as im, type Pack } from './store.svelte';
  /** One .kara file: upload, list the contents, and import after confirmation. */
  let { p }: { p: Pack } = $props();
  const songs = $derived(p.info?.songs ?? []),
    dups = $derived(songs.filter((s) => s.duplicate_of && !s.problem)),
    broken = $derived(songs.filter((s) => s.problem).length),
    busy = $derived(p.phase === 'import');
  /** With "Skip" selected, songs already in the library are not imported. */
  const real = $derived(
      songs.filter(
        (s) => p.picked.has(s.index) && !s.problem && !(p.dup === 'skip' && s.duplicate_of),
      ),
    ),
    size = $derived(real.reduce((n, s) => n + s.bytes, 0)),
    time = $derived(real.reduce((n, s) => n + s.duration_ms, 0));
  const rows = $derived(
    songs.map((s) => ({
      key: s.index,
      title: s.title,
      sub: [s.artist, s.has_video ? t('import.ar.video') : '', bytes(s.bytes)]
        .filter(Boolean)
        .join(t('common.sep.comma')),
      time: s.duration_ms,
      bad: s.problem ?? undefined,
      tag: s.duplicate_of && !s.problem ? t('import.in_library') : undefined,
      disabled: !!s.problem || (p.dup === 'skip' && !!s.duplicate_of),
    })),
  );
  const left = $derived.by(() => {
    if (!p.eta) return '';
    const e = eta(p.eta);
    return t('import.eta', { t: t(`import.eta_${e.unit}`, { n: e.n }) });
  });
</script>

<section aria-busy={p.phase === 'upload' || p.phase === 'read' || busy}>
  <header>
    <h2 class="cut" title={p.name}>{p.info?.playlist_name || p.name}</h2>
    <IconButton
      label="{p.phase === 'upload' ? t('import.ar.stop') : t('import.remove')}{t(
        'common.sep.colon',
      )}{p.name}"
      disabled={busy}
      onclick={() => im.dropPack(p.key)}
    >
      <X size={20} />
    </IconButton>
  </header>
  {#if p.phase === 'upload'}
    <p class="num" role="status">
      {p.sent
        ? t('import.ar.uploading', { a: bytes(p.sent * p.file.size), b: bytes(p.file.size) })
        : t('import.ar.wait')}{#if left}　{left}{/if}
    </p>
    <i
      class="bar"
      role="progressbar"
      aria-label={p.name}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(p.sent * 100)}
    >
      <u style:transform="scaleX({p.sent})"></u>
    </i>
    <p class="dim">{t('import.ar.keep_open')}</p>
  {:else if p.phase === 'read'}<p role="status">{t('import.ar.reading')}</p>
  {:else if p.phase === 'error'}<p class="err" role="alert">{p.error}</p>
    <div><Button onclick={() => im.retryPack(p)}>{t('import.retry')}</Button></div>
  {:else if p.phase === 'done'}
    <p class="ok" role="status">{t('import.ar.done', { n: p.songs.length })}</p>
    <div class="act">
      {#if p.songs.length === 1}<Button
          variant="primary"
          onclick={() => enqueue(p.songs[0].id, p.songs[0].title)}
        >
          <ListPlus size={20} />{t('import.add')}
        </Button><Button href="/songs/{p.songs[0].id}">{t('import.view')}</Button>{:else}<Button
          variant="primary"
          href="/?sort=added"
        >
          {t('import.ar.go')}
        </Button>{/if}
    </div>
  {:else}
    {#if broken}<p class="warn">{t('import.ar.broken', { n: broken })}</p>{/if}
    <Check {rows} picked={p.picked} onpick={(s) => (p.picked = s)} disabled={busy} label={p.name}>
      {#snippet summary()}{t('import.batch.count', {
          n: real.length,
          all: songs.length,
        })}{#if time}{t('common.sep.comma')}{span(time)}{t('common.sep.comma')}{bytes(
            size,
          )}{/if}{/snippet}
    </Check>
    {#if dups.length}<div class="dup">
        <b>{t('import.ar.dup', { n: dups.length })}</b><Choice
          label={t('import.ar.dup', { n: dups.length })}
          value={p.dup}
          onchange={(v) => (p.dup = v)}
          options={(['skip', 'replace', 'keep_both'] as const).map((v) => ({
            value: v,
            label: t(`import.ar.${v}`),
            hint: t(`import.ar.${v}_h`),
          }))}
        />
      </div>{/if}
    {#if p.info?.playlist_name}<div>
        <Toggle
          bind:checked={p.list}
          disabled={busy}
          label={t('import.ar.make_list')}
          hint={t('import.ar.make_list_h')}
        />{#if p.list}<Field
            label={t('import.batch.list_name')}
            maxlength={80}
            bind:value={p.listName}
          />{/if}
      </div>{/if}
    {#if p.error}<p class="err" role="alert">{p.error}</p>{/if}
    <div class="act end">
      <Button variant="primary" {busy} disabled={!real.length} onclick={() => im.importPack(p)}>
        {t('import.batch.start', { n: real.length })}
      </Button>
    </div>
  {/if}
</section>

<style>
  section {
    display: grid;
    gap: 12px;
  }
  header {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    min-height: var(--ctl);
  }
  p {
    font-size: var(--t-sm);
  }
  .err {
    color: var(--bad);
  }
  .warn {
    color: var(--warn);
  }
  .ok {
    color: var(--good);
  }
  .bar {
    height: 4px;
    border-radius: 2px;
    background: var(--fill-2);
    overflow: hidden;
  }
  .bar u {
    display: block;
    height: 100%;
    background: var(--accent);
    transform-origin: 0;
    transition: transform 0.2s linear;
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  .end {
    justify-content: flex-end;
  }
  .dup {
    display: grid;
    gap: 8px;
  }
  .dup b {
    font-weight: 700;
  }
  @media (max-width: 759px) {
    .end :global(button) {
      width: 100%;
    }
  }
</style>
