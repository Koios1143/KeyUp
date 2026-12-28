<script lang="ts">
  import { Mic, MicOff, MicVocal } from '@lucide/svelte';
  import type { Room } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { rtc } from '@/lib/rtc';
  import { isTogether } from '@/lib/rtc/delays';
  import CallStrip from '@/lib/rtc/CallStrip.svelte';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';

  let { room }: { room: Room } = $props();
  const secure = $derived(session.info?.secure_urls[0]);
  async function join() {
    rtc.joinCall();
    await rtc.micOn();
  }
</script>

{#if isTogether(room)}
  <h2>{t('room.modes.together')}</h2>
  <p class="dim">{t('room.together_hint')}</p>
  <div class="act">
    <Button variant="primary" href="/stage"><MicVocal size={20} />{t('room.enter_lobby')}</Button>
  </div>
{:else}
  <h2>{t('room.call')}</h2>
  {#if !isSecureContext}<p class="warn">{t('room.needs_https')}</p>
    {#if secure}<div class="act">
        <Button variant="primary" href="{secure.replace(/\/$/, '')}/r/{room.code}">
          {t('remote.mic.insecure_go')}
        </Button>
      </div>
      <p class="dim">{t('remote.mic.insecure_step')}</p>{/if}
  {:else}
    <p class="dim">{t('room.call_hint')}</p>
    <p class={{ warn: room.current }}>{t('room.stage_hint')}</p>
    {#if rtc.full}<p class="warn">{t('room.call_full')}</p>{/if}
    {#if rtc.use.call && !rtc.full}<div class="strip"><CallStrip names /></div>
      {#if !rtc.peers.length}<p class="dim">{t('room.no_one')}</p>{/if}{/if}
    {#if rtc.mic === 'error' && rtc.micError}<p class="bad" role="alert">
        {t(`remote.mic.error.${rtc.micError}`)}
      </p>{/if}
    {#if rtc.use.call && rtc.silenced}<p class="warn" role="status">
        {t('room.muted_by_host')}
      </p>{/if}
    <div class="act">
      <Button variant="primary" href="/stage"><MicVocal size={20} />{t('room.open_stage')}</Button>
      {#if !rtc.use.call}<Button busy={rtc.mic === 'asking'} onclick={join}>
          <Mic size={20} />{t('room.join_call')}
        </Button>
      {:else}{#if rtc.mic === 'on'}<Button
            pressed={rtc.muted}
            onclick={() => rtc.setMuted(!rtc.muted)}
          >
            {#if rtc.muted}<MicOff size={20} />{t('room.unmute')}{:else}<Mic size={20} />{t(
                'room.mute',
              )}{/if}
          </Button>{:else}<Button busy={rtc.mic === 'asking'} onclick={() => rtc.micOn()}>
            <Mic size={20} />{t('remote.mic.enable')}
          </Button>{/if}<Button variant="ghost" onclick={() => rtc.leaveCall()}>
          {t('room.leave_call')}
        </Button>{/if}
    </div>
    <p class="dim small">
      {#if rtc.use.call && rtc.heardMs !== null}{t('room.heard', {
          ms: Math.round(rtc.heardMs),
        })}{/if}{#if rtc.delay > 0}{t('room.my_delay', { ms: rtc.delay })}{/if}
    </p>
  {/if}
{/if}

<style>
  p {
    max-width: 60ch;
  }
  h2 + p {
    margin-top: 4px;
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin: 16px 0 10px;
  }
  .strip {
    margin-top: 16px;
  }
  .warn {
    color: var(--warn);
  }
  .bad {
    color: var(--bad);
    margin-top: 10px;
  }
  .small {
    font-size: var(--t-sm);
  }
</style>
