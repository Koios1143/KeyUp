<script lang="ts">
  import { api, ApiFail, type Playlist } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { sharing, visibility, type Visibility } from '@/lib/playlists';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';

  /** Create a playlist, or edit its name and sharing scope. */
  let {
    open = $bindable(false),
    list = null,
    onsaved,
  }: { open?: boolean; list?: Playlist | null; onsaved: (l: Playlist) => void } = $props();
  const id = $props.id(),
    VIS: Visibility[] = ['private', 'shared', 'open'];
  let name = $state(''),
    vis = $state<Visibility>('private'),
    busy = $state(false),
    error = $state<string | null>(null);
  $effect(() => {
    if (open) {
      name = list?.name ?? '';
      vis = list ? visibility(list) : 'private';
      error = null;
    }
  });
  async function save(e: SubmitEvent) {
    e.preventDefault();
    const n = name.trim();
    if (!n) {
      error = t('playlists.name_required');
      return;
    }
    busy = true;
    error = null;
    try {
      const b = { name: n, ...sharing(vis) };
      const l = list ? await api.patchPlaylist(list.id, b) : await api.createPlaylist(b);
      open = false;
      onsaved(l);
    } catch (x) {
      error = t(`error.${x instanceof ApiFail ? x.code : 'internal'}`);
    }
    busy = false;
  }
</script>

<Sheet bind:open title={list ? t('playlists.edit') : t('playlists.create')} center>
  <form {id} onsubmit={save} {@attach (f: HTMLFormElement) => f.querySelector('input')?.focus()}>
    <Field
      label={t('playlists.name')}
      bind:value={name}
      maxlength={80}
      autocomplete="off"
      {error}
    />
    <div>
      <b>{t('playlists.visibility')}</b><Segmented
        bind:value={vis}
        label={t('playlists.visibility')}
        options={VIS.map((value) => ({ value, label: t(`playlists.vis.${value}`) }))}
      /><small>{t(`playlists.vis_hint.${vis}`)}</small>
    </div>
    {#if list}<small>{t('playlists.cover_hint')}</small>{/if}
  </form>
  {#snippet footer()}<Button variant="ghost" onclick={() => (open = false)}>
      {t('common.cancel')}
    </Button><Button variant="primary" type="submit" form={id} {busy}>
      {list ? t('common.save') : t('playlists.create_do')}
    </Button>{/snippet}
</Sheet>

<style>
  form {
    display: grid;
    gap: 22px;
  }
  form div {
    display: grid;
    gap: 8px;
    justify-items: start;
  }
  b {
    font-weight: 700;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  @media (max-width: 420px) {
    form div :global(label) {
      padding: 0 12px;
    }
  }
</style>
