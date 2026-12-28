<script lang="ts">
  import { X } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Pick from '../settings/Pick.svelte';
  import { tooLong } from './allowed';
  import Check from './Check.svelte';
  import { listKind, span } from './parse';
  import { siteName, siteOf } from './servers.svelte';
  import { imports as im, type Batch } from './store.svelte';
  /** Checklist after expanding several links or a playlist. */
  let { b }: { b: Batch } = $props();
  const id = $props.id(),
    busy = $derived(b.phase === 'sending'),
    inLib = $derived(b.hits.filter((h) => h.song_id).length),
    chosen = $derived(im.chosen),
    total = $derived(chosen.reduce((n, h) => n + (h.duration_ms ?? 0), 0)),
    singles = $derived(b.urls.filter((u) => listKind(u) !== 'list').length);
  const rows = $derived(
    b.hits.map((h) => ({
      key: h.url,
      title: h.title,
      sub: [siteOf(h) === 'other' ? '' : siteName(siteOf(h)), h.uploader, h.album]
        .filter(Boolean)
        .join(t('common.sep.comma')),
      thumb: h.thumbnail ?? null,
      time: h.duration_ms,
      tag: h.song_id ? t('import.in_library') : undefined,
      bad: tooLong(h.duration_ms) ?? undefined,
      disabled: !!tooLong(h.duration_ms) || (!!h.song_id && !im.target),
    })),
  );
</script>

<section id="batch" aria-busy={b.phase !== 'ready'}>
  <header>
    <h2>{t('import.batch.title')}</h2>
    <IconButton label={t('import.batch.close')} disabled={busy} onclick={() => im.closeBatch()}>
      <X size={20} />
    </IconButton>
  </header>
  {#if b.phase === 'loading'}<p class="wait" role="status">
      {b.urls.length > 1
        ? t('import.batch.reading_n', { n: b.urls.length })
        : t('import.batch.reading')}<span>{t('import.batch.reading_hint')}</span>
    </p>{/if}
  {#if b.error}<p class="err" role="alert">{b.error}</p>
    {#if !b.hits.length}<div class="act">
        <Button variant="primary" onclick={() => im.resolve(b.urls)}>
          {t('import.retry')}
        </Button>{#if singles}<Button onclick={() => im.batchToDrafts()}>
            {t('import.batch.anyway', { n: singles })}
          </Button>{/if}
      </div>{/if}{/if}
  {#if b.hits.length}
    {#if b.missing}<p class="warn">{t('import.batch.missing', { n: b.missing })}</p>{/if}
    <Check
      {rows}
      picked={im.picked}
      onpick={(s) => (im.picked = s)}
      disabled={busy}
      label={t('import.batch.title')}
    >
      {#snippet summary()}{t('import.batch.count', {
          n: chosen.length,
          all: b.hits.length,
        })}{#if total}{t('common.sep.comma')}{span(total)}{/if}{#if inLib}{t('common.sep.comma')}{t(
            'import.batch.in_library',
            { n: inLib },
          )}{/if}{/snippet}
    </Check>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        im.startBatch();
      }}
    >
      <div class="to">
        <b id="{id}-t">{t('import.batch.to')}</b><Pick
          label={t('import.batch.to')}
          value={im.target}
          disabled={busy}
          options={[
            { value: '', label: t('import.batch.no_list') },
            ...im.lists.map((l) => ({ value: l.id, label: l.name })),
            { value: 'new', label: t('import.batch.new_list') },
          ]}
          onchange={(v) => (im.target = v)}
        />
      </div>
      {#if im.target === 'new'}<div class="name">
          <Field
            label={t('import.batch.list_name')}
            maxlength={80}
            required
            disabled={busy}
            autocomplete="off"
            bind:value={im.listName}
          />
        </div>{/if}
      <Button
        variant="primary"
        type="submit"
        {busy}
        disabled={!chosen.length || (im.target === 'new' && !im.listName.trim())}
      >
        {t('import.batch.start', { n: chosen.length })}
      </Button>
    </form>
    <p class="dim">{im.target ? t('import.batch.list_hint') : t('import.batch.bg_hint')}</p>
  {/if}
</section>

<style>
  section {
    scroll-margin-top: calc(var(--nav-h) + 16px);
    display: grid;
    gap: 12px;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: var(--ctl);
  }
  form {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    gap: 16px 20px;
  }
  form > :global(button) {
    margin-left: auto;
  }
  .to {
    display: grid;
    gap: 6px;
    justify-items: start;
    min-width: 0;
  }
  .to b {
    font-weight: 700;
  }
  .name {
    flex: 1 1 220px;
    max-width: 360px;
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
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
  .wait {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 12px;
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
  @media (max-width: 759px) {
    form > :global(button) {
      width: 100%;
      margin: 0;
    }
    .name {
      flex-basis: 100%;
      max-width: none;
    }
  }
</style>
