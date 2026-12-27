<script lang="ts">
  import { X } from '@lucide/svelte';
  import { api, type Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import SongLine from '@/lib/songs/SongLine.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import { songOf, wantSongs } from './songs.svelte';
  let { value = $bindable() }: { value: string | null } = $props();
  let q = $state(''),
    hits = $state.raw<Song[]>([]);
  let timer: ReturnType<typeof setTimeout>,
    seq = 0;
  $effect(() => {
    if (value) wantSongs([value]);
  });
  const song = $derived(value ? songOf(value) : null);
  function find() {
    clearTimeout(timer);
    const n = ++seq;
    if (!q.trim()) return void (hits = []);
    timer = setTimeout(async () => {
      const r = await api.songs({ q: q.trim(), limit: 6 }).catch(() => null);
      if (n === seq) hits = r?.items.slice(0, 6) ?? [];
    }, 180);
  }
</script>

{#if value}<div class="lab">{t('profile.edit.song')}</div>
  <div class="cur">
    {#if song}<SongLine {song} />{:else}<b class="cut">
        {t('profile.page.song_gone')}
      </b>{/if}<IconButton label={t('profile.edit.song_clear')} onclick={() => (value = null)}>
      <X size={20} />
    </IconButton>
  </div>
{:else}<Field
    label={t('profile.edit.song')}
    placeholder={t('profile.edit.song_find')}
    autocomplete="off"
    bind:value={q}
    oninput={find}
  />
  {#if hits.length}<ul>
      {#each hits as s (s.id)}<li>
          <button
            type="button"
            onclick={() => {
              value = s.id;
              q = '';
              hits = [];
            }}
          >
            <SongLine song={s} size={40} />
          </button>
        </li>{/each}
    </ul>{/if}{/if}

<style>
  .lab {
    font-weight: 700;
    margin-bottom: 8px;
  }
  .cur,
  button {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .cur > b {
    flex: 1;
  }
  button {
    width: 100%;
    padding: 6px 8px;
    border-radius: 10px;
  }
  button:hover {
    background: var(--fill);
  }
  ul {
    margin: 6px -8px 0;
  }
  b {
    font-weight: 700;
  }
</style>
