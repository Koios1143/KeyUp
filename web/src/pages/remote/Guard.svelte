<script lang="ts">
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import GuardChoice from '@/lib/ui/GuardChoice.svelte';
  import { party } from './party.svelte';
  /**
   * Howling prevention setting shared by the whole room. Members and the room host can change it;
   * guests only see the current state.
   */
</script>

{#if room.room?.feedback}
  <div class="g">
    <span><b>{t('remote.guard.title')}</b><small>{t('remote.guard.hint')}</small></span><GuardChoice
      value={room.room.feedback.setting ?? null}
      readonly={!party.can.admin}
      onchange={(on) => room.send({ type: 'set_feedback_guard', on })}
    />
  </div>
{/if}

<style>
  .g {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px 20px;
    padding: 14px 0;
  }
  span {
    flex: 1 1 200px;
  }
  span b,
  small {
    display: block;
  }
  small {
    color: var(--ink-2);
    font-size: var(--t-xs);
  }
</style>
