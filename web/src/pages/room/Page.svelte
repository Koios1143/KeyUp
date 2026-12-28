<script lang="ts">
  import { onMount } from 'svelte';
  import { t } from '@/lib/i18n';
  import { isOnline, rtc } from '@/lib/rtc';
  import { room } from '@/lib/state/room.svelte';
  import { hostName } from '@/lib/state/where.svelte';
  import { session, single } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Empty from '@/lib/ui/Empty.svelte';
  import { listen } from '@/app/queue/sound.svelte';
  import { party } from '../remote/party.svelte';
  import Call from './Call.svelte';
  import Ask from './Ask.svelte';
  import Check from './Check.svelte';
  import Create from './Create.svelte';
  import EnterCode from './EnterCode.svelte';
  import Invite from './Invite.svelte';
  import Members from './Members.svelte';
  import Mode from './Mode.svelte';
  import Refused from './Refused.svelte';

  const r = $derived(room.room),
    online = $derived(isOnline(r)),
    admin = $derived(party.can.admin);
  let closing = $state(false);
  onMount(() => rtc.listen());
  function leave() {
    rtc.leaveCall();
    listen.forget();
    room.enter(null, { kind: 'remote' });
  }
  /**
   * Joined an in-person room from a phone or another device. The owner and the stage always stay in
   * this room, so no leave option is offered.
   */
  const visitor = $derived(
    !session.isOwner && r?.members.find((m) => m.id === room.memberId)?.kind !== 'stage',
  );
</script>

<svelte:head><title>{t('room.title')}</title></svelte:head>
<main class="page">
  {#if r}
    <h1>{r.name}</h1>
    <section class="top">
      <Invite room={r} />
      <div><Members room={r} {online} {admin} /></div>
    </section>
    {#if online}
      <section class="two">
        <div><Call room={r} /></div>
        <div><Mode room={r} {admin} /></div>
      </section>
      <section><Check /></section>
      <section class="two">
        <div>
          <h2>{t('room.enter')}</h2>
          <EnterCode />
        </div>
        <div>
          <h2>{t('room.leave')}</h2>
          <p class="dim">{t('room.leave_hint')}</p>
          <Button onclick={leave}>{t('room.leave')}</Button>{#if party.can.close}<div class="end">
              <p class="dim">{t('room.close_about')}</p>
              <Button variant="danger" onclick={() => (closing = true)}>{t('room.close')}</Button>
            </div>{/if}
        </div>
      </section>
      <Ask
        bind:open={closing}
        title={t('room.close_ask', { name: r.name })}
        hint={t('room.close_hint')}
        action={t('room.close')}
        onyes={() => {
          listen.forget();
          room.close();
        }}
      />
    {:else}
      {#if !single()}<p class="dim">{t('room.local_sound', { name: hostName() })}</p>
        <section class="two">
          <div><Create /></div>
          <div class="enter">
            <h2>{t('room.enter')}</h2>
            <EnterCode />
          </div>
        </section>{/if}
      {#if visitor}<section>
          <h2>{t('room.leave')}</h2>
          <p class="dim">{t('room.leave_local_hint')}</p>
          <Button onclick={() => room.leave()}>{t('room.leave')}</Button>
        </section>{/if}
    {/if}
  {:else if room.refused}<Refused />
  {:else}<Empty title={t('common.loading')} />{/if}
</main>

<style>
  h1 {
    margin-bottom: 24px;
    overflow-wrap: anywhere;
  }
  .top,
  .two {
    display: grid;
    gap: 40px 72px;
    align-items: start;
  }
  h2 + :global(form),
  h2 + p {
    margin-top: 12px;
  }
  p + .two {
    margin-top: 40px;
  }
  p + :global(.b) {
    margin-top: 14px;
  }
  .end {
    margin-top: 28px;
  }
  @media (min-width: 900px) {
    .top,
    .two {
      grid-template-columns: 1fr 1fr;
    }
  }
</style>
