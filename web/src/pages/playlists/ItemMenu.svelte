<script lang="ts">
  import { ArrowUpToLine, BookmarkPlus, Info, ListPlus, Trash2 } from '@lucide/svelte';
  import type { PlaylistItem } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import { keyText } from '@/lib/ui/format';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import Stepper from '@/lib/ui/Stepper.svelte';

  type Action = 'add' | 'next' | 'other' | 'remove';
  let {
    item,
    editable,
    canAdd,
    canNext,
    onclose,
    onaction,
    onkey,
  }: {
    item: PlaylistItem | null;
    editable: boolean;
    canAdd: boolean;
    canNext: boolean;
    onclose: () => void;
    onaction: (a: Action, i: PlaylistItem) => void;
    onkey: (key: number | null) => void;
  } = $props();
  let open = $state(false);
  $effect(() => {
    open = !!item;
  });
  $effect(() => {
    if (!open && item) onclose();
  });
  const run = (a: Action) => {
    const i = item;
    onclose();
    if (i) onaction(a, i);
  };
</script>

<Sheet bind:open title={item?.song?.title ?? item?.job?.title ?? ''} center>
  {#if item}<div class="menu">
      {#if item.song}
        <Button variant="ghost" disabled={!canAdd} onclick={() => run('add')}>
          <ListPlus size={20} />{t('songs.add')}
        </Button>
        {#if canNext}<Button variant="ghost" onclick={() => run('next')}>
            <ArrowUpToLine size={20} />{t('playlists.next')}
          </Button>{/if}
        <Button variant="ghost" onclick={() => run('other')}>
          <BookmarkPlus size={20} />{t('playlists.to_other')}
        </Button>
        <Button variant="ghost" href="/songs/{item.song.id}">
          <Info size={20} />{t('songs.details')}
        </Button>
      {:else}<Button variant="ghost" href="/import">
          <Info size={20} />{t('playlists.see_import')}
        </Button>{/if}
      {#if editable}<Button variant="ghost" onclick={() => run('remove')}>
          <Trash2 size={20} />{t('playlists.remove')}
        </Button>{/if}
    </div>
    {#if editable && item.song}
      <div class="key">
        <div>
          <b>{t('common.key')}</b><Stepper
            value={item.key ?? 0}
            min={-12}
            max={12}
            label={t('common.key')}
            format={(v) => (item?.key == null ? t('playlists.key_auto') : keyText(v))}
            onchange={onkey}
          />{#if item.key != null}<Button variant="ghost" onclick={() => onkey(null)}>
              {t('playlists.key_use_auto')}
            </Button>{/if}
        </div>
        <small>{t('playlists.key_hint')}</small>
      </div>
    {/if}{/if}
</Sheet>

<style>
  .menu {
    display: grid;
    justify-items: start;
    margin-left: -20px;
  }
  .key {
    margin-top: 14px;
    padding-top: 16px;
    border-top: 1px solid var(--line);
  }
  .key div {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 14px;
  }
  b {
    font-weight: 700;
  }
  small {
    display: block;
    margin-top: 8px;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
</style>
