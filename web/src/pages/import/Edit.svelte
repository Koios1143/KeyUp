<script lang="ts">
  import { FileText } from '@lucide/svelte';
  import type { Lang } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import { LYRICS_MAX, lyricsTooBig } from '@/lib/ui/lyrics';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import Pick from '../settings/Pick.svelte';
  import { readText } from './files';
  import { LANGS } from './parse';
  import type { Draft } from './store.svelte';
  /** Optional information before importing. */
  let {
    open = $bindable(false),
    draft,
    onstart,
  }: { open?: boolean; draft: Draft | null; onstart: (d: Draft) => void } = $props();
  const id = $props.id();
  let file = $state<HTMLInputElement>(),
    tooBig = $state(false);
  $effect(() => {
    if (open) tooBig = false;
  });
</script>

<Sheet bind:open title={t('import.form.heading')}>
  {#if draft}
    <form
      id="{id}-f"
      onsubmit={(e) => {
        e.preventDefault();
        open = false;
        onstart(draft);
      }}
    >
      <p class="dim name">{draft.name}</p>
      <Field
        label={t('import.form.title')}
        placeholder={t('import.form.auto')}
        maxlength={300}
        bind:value={draft.title}
      />
      <Field
        label={t('import.form.artist')}
        placeholder={t('import.form.auto')}
        maxlength={300}
        bind:value={draft.artist}
      />
      <div class="f">
        <b>{t('import.form.lang')}</b><Pick
          label={t('import.form.lang')}
          value={draft.lang}
          options={[
            { value: '' as Lang | '', label: t('import.form.lang_auto') },
            ...LANGS.map((l) => ({ value: l as Lang | '', label: t(`common.lang.${l}`) })),
          ]}
          onchange={(v) => (draft.lang = v)}
        />
      </div>
      <div class="f">
        <label for="{id}-l">{t('import.form.lyrics')}</label><textarea
          id="{id}-l"
          rows="7"
          bind:value={draft.lyrics}
          aria-describedby="{id}-h"
          spellcheck="false"></textarea><small id="{id}-h">
          {t('import.form.lyrics_hint')}
        </small>{#if tooBig || lyricsTooBig(draft.lyrics)}<p class="bad" role="alert">
            {t('editor.source.too_big')}
          </p>{/if}
        <Button onclick={() => file?.click()}>
          <FileText size={18} />{t('import.form.lyrics_file')}
        </Button><input
          bind:this={file}
          type="file"
          accept=".lrc,.txt,text/plain"
          hidden
          onchange={async (e) => {
            const f = e.currentTarget.files?.[0];
            tooBig = !!f && f.size > LYRICS_MAX;
            if (f && !tooBig) draft.lyrics = await readText(f);
            e.currentTarget.value = '';
          }}
        />
      </div>
      <div>
        {#if session.info?.features.video !== false}<Toggle
            bind:checked={draft.keep_video}
            label={t('import.form.keep_video')}
            hint={t('import.form.keep_video_hint')}
          />{/if}<Toggle bind:checked={draft.enqueue} label={t('import.form.enqueue')} />
      </div>
    </form>
  {/if}
  {#snippet footer()}<Button
      variant="primary"
      type="submit"
      form="{id}-f"
      disabled={!!draft && lyricsTooBig(draft.lyrics)}
    >
      {t('import.start')}
    </Button>{/snippet}
</Sheet>

<style>
  .bad {
    color: var(--bad);
  }
  form {
    display: grid;
    gap: 20px;
  }
  .name {
    overflow-wrap: anywhere;
    font-size: var(--t-sm);
  }
  .f {
    display: grid;
    gap: 8px;
    justify-items: start;
  }
  b,
  label {
    font-weight: 700;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  textarea {
    width: 100%;
    resize: vertical;
    padding: 12px 16px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--fill);
    line-height: 1.6;
    caret-color: var(--accent);
  }
  textarea:focus {
    outline: 0;
    border-color: rgb(255 255 255 / 0.6);
  }
</style>
