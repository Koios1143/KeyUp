<script lang="ts">
  import { Upload } from '@lucide/svelte';
  import { api, ApiFail, type Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { exportBytes } from '@/lib/playlists';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { bytes } from '@/lib/ui/format';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';

  /**
   * Exports as .kara. With `playlistId` set, the whole playlist is exported and the file is named
   * after the playlist. `ondone` is called after the download starts.
   */
  let {
    open = $bindable(false),
    songs,
    skipped = 0,
    playlistId = null,
    ondone,
  }: {
    open?: boolean;
    songs: Song[];
    skipped?: number;
    playlistId?: string | null;
    ondone?: () => void;
  } = $props();
  let video = $state(true),
    original = $state(false),
    busy = $state(false);
  const unique = $derived(new Set(songs.map((s) => s.id)).size),
    size = $derived(exportBytes(songs, video, original));
  /** Songs in simple mode always include the original track, so there is no choice. */
  const separated = $derived(songs.some((s) => s.stems.instrumental));
  async function go() {
    busy = true;
    try {
      const r = await api.exportSongs({
        song_ids: playlistId ? [] : [...new Set(songs.map((s) => s.id))],
        playlist_id: playlistId,
        video,
        original,
      });
      const a = document.createElement('a');
      a.href = r.download_url;
      a.download = '';
      document.body.append(a);
      a.click();
      a.remove();
      toast(
        r.skipped?.length
          ? t('playlists.exp.started_some', { n: r.skipped.length })
          : t('playlists.exp.started'),
      );
      open = false;
      ondone?.();
    } catch (e) {
      toast(t(`error.${e instanceof ApiFail ? e.code : 'internal'}`), 'bad');
    }
    busy = false;
  }
</script>

<Sheet bind:open title={t('playlists.exp.title')} center>
  <p class="dim">{t('playlists.exp.hint')}</p>
  <div>
    {#if songs.some((s) => s.video)}<Toggle
        bind:checked={video}
        label={t('playlists.exp.video')}
      />{/if}{#if separated}<Toggle
        bind:checked={original}
        label={t('playlists.exp.original')}
        hint={t('playlists.exp.original_hint')}
      />{/if}
  </div>
  <p class="num">
    <b>{t('playlists.exp.size', { n: unique, size: bytes(size) })}</b>{#if skipped}<small>
        {t('playlists.exp.skipped', { n: skipped })}
      </small>{/if}
  </p>
  {#snippet footer()}<Button variant="ghost" onclick={() => (open = false)}>
      {t('common.cancel')}
    </Button><Button variant="primary" {busy} disabled={!unique} onclick={go}>
      <Upload size={20} />{t('playlists.exp.go')}
    </Button>{/snippet}
</Sheet>

<style>
  div {
    margin: 14px 0;
  }
  b {
    font-weight: 700;
  }
  small {
    display: block;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
</style>
