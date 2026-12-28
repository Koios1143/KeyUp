<script lang="ts">
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Empty from '@/lib/ui/Empty.svelte';
  import EnterCode from './EnterCode.svelte';
  /**
   * Screen shown when not in any room. Being asked to leave or the room closing is explained, and
   * the user decides what to do next.
   */
  const why = $derived(
      room.refused === 'removed_from_room' || room.refused === 'room_closed' ? room.refused : null,
    ),
    local = $derived(room.local === false || why === 'room_closed');
</script>

{#if why}<Empty
    title={t(why === 'room_closed' ? 'room.closed_title' : 'room.removed_title')}
    hint={t(`error.${why}`)}
  >
    <div class="next">
      <Button variant="primary" onclick={() => room.enter(null, { kind: 'remote' })}>
        {local ? t('room.to_local') : t('common.retry')}
      </Button>
      <div class="code">
        <p class="dim">{t('room.enter')}</p>
        <EnterCode />
      </div>
    </div>
  </Empty>
{:else if room.refused === 'left'}<Empty title={t('room.removed_title')}>
    <div class="next">
      <Button variant="primary" onclick={() => room.comeBack()}>{t('room.rejoin')}</Button>
      <div class="code">
        <p class="dim">{t('room.enter')}</p>
        <EnterCode />
      </div>
    </div>
  </Empty>
{:else if room.refused === 'feature_disabled'}<Empty
    title={t('remote.off_by_host')}
    hint={t('remote.off_hint')}
  >
    <Button variant="primary" href="/">{t('common.go_songs')}</Button><Button
      onclick={() => room.rejoin()}
    >
      {t('common.retry')}
    </Button>
  </Empty>
{:else}<Empty title={t('remote.not_joined')} hint={t('remote.not_joined_hint')}>
    <EnterCode />
  </Empty>{/if}

<style>
  .next {
    display: grid;
    justify-items: center;
    gap: 28px;
  }
  .code {
    display: grid;
    gap: 8px;
  }
</style>
