<script lang="ts">
  import { go } from '@/app/router.svelte';
  import { listen } from '@/app/queue/sound.svelte';
  import { t } from '@/lib/i18n';
  import { ConnectionCheck } from '@/lib/net-check';
  import { rtc } from '@/lib/rtc';
  import { room } from '@/lib/state/room.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { party } from '@/pages/remote/party.svelte';
  import Ask from '@/pages/room/Ask.svelte';
  import Members from '@/pages/room/Members.svelte';
  import Mode from '@/pages/room/Mode.svelte';
  /**
   * Room members and play mode. Changed while staying on the stage, so preparation and loading
   * progress are not lost.
   */
  let { open = $bindable(false) }: { open?: boolean } = $props();
  const r = $derived(room.room),
    admin = $derived(party.can.admin);
  let closing = $state(false);
  function leave() {
    open = false;
    rtc.leaveCall();
    listen.forget();
    room.enter(null, { kind: 'remote' });
    go('/');
  }
</script>

<Sheet bind:open title={t('together.settings')}>
  {#if r}
    <Members room={r} online {admin} />
    <section><Mode room={r} {admin} /></section>
    <section>
      <h2>{t('link.check.title')}</h2>
      <ConnectionCheck code={r.code} />
    </section>
    <div class="end">
      <Button onclick={leave}>{t('room.leave')}</Button>{#if party.can.close}<Button
          variant="danger"
          onclick={() => (closing = true)}
        >
          {t('room.close')}
        </Button>{/if}
    </div>
  {/if}
</Sheet>
{#if r}<Ask
    bind:open={closing}
    title={t('room.close_ask', { name: r.name })}
    hint={t('room.close_hint')}
    action={t('room.close')}
    onyes={() => {
      open = false;
      listen.forget();
      room.close();
      go('/');
    }}
  />{/if}

<style>
  section {
    margin-top: 28px;
  }
  h2 {
    font-size: var(--t-lg);
    margin-bottom: 10px;
  }
  .end {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin-top: 28px;
  }
</style>
