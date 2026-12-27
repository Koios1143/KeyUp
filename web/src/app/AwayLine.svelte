<script lang="ts">
  import { Pause } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import { rtc } from '@/lib/rtc';
  import { hostName } from '@/lib/state/where.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { away } from './away.svelte';
  import { go } from './router.svelte';
  /** 人在線上房間時，主機還在播的歌：可以直接暫停，或回去控制。 */
  function back() {
    rtc.leaveCall();
    away.back();
    go('/remote');
  }
</script>

<div class="line">
  <p role="status">
    <span>{t('room.away_room.playing', { name: hostName() })}</span><b class="cut">
      {away.playing?.song.title}
    </b>
  </p>
  <Button variant="soft" disabled={away.busy} onclick={() => away.pause()}>
    <Pause size={18} fill="currentColor" />{t('common.pause')}
  </Button>
  <Button variant="ghost" onclick={back}>{t('room.away_room.back')}</Button>
</div>

<style>
  .line {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 56px;
  }
  p {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 0 12px;
    margin: 0;
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  span {
    white-space: nowrap;
  }
  b {
    min-width: 0;
    color: var(--ink);
  }
  @media (max-width: 759px) {
    p {
      flex-direction: column;
    }
    p b {
      max-width: 100%;
    }
  }
</style>
