<script lang="ts">
  import { Mic, MicOff, Smartphone, Volume2 } from '@lucide/svelte';
  import { t } from '../i18n';
  import { room } from '../state/room.svelte';
  import Avatar from '../ui/Avatar.svelte';
  import IconButton from '../ui/IconButton.svelte';
  import { rtc } from '.';
  import type { PeerView } from './rtc.svelte';

  /**
   * Call status bar: who is online, who is making sound, and your own mute button. Shows nothing
   * without a call or a phone microphone. The stage can place it directly on screen without a
   * frame. `names` shows names and latency and omits the mute button (the page provides it).
   */
  let { names = false, size = 40 }: { names?: boolean; size?: number } = $props();
  const me = $derived(room.room?.members.find((m) => m.id === room.memberId)),
    show = $derived(rtc.use.call || rtc.peers.length > 0);
  const note = (p: PeerView) =>
    p.state === 'reconnecting'
      ? t('room.reconnecting')
      : p.state !== 'connected'
        ? t('room.connecting')
        : p.latencyMs === null
          ? t(`room.quality.${p.quality}`)
          : `${Math.round(p.latencyMs)} ms`;
  const say = (p: PeerView) =>
    [
      p.profile?.name,
      note(p),
      p.muted ? t('remote.mic.muted') : '',
      p.quality === 'poor' ? t('room.quality.poor') : '',
    ]
      .filter(Boolean)
      .join(t('common.sep.comma'));
</script>

{#if show}
  <div
    class={['strip', { names }]}
    role="group"
    aria-label={t('room.call')}
    style:--size="{size}px"
  >
    {#if rtc.use.call}
      <span class="p" title={me?.profile?.name}>
        <span class="face" style:--l={rtc.muted ? 0 : rtc.level}>
          <Avatar profile={me?.profile} {size} />
        </span>{#if names}<small class="cut">{t('room.you')}</small>{/if}
      </span>
      {#if !names}<IconButton
          label={rtc.mic !== 'on'
            ? t('remote.mic.enable')
            : rtc.muted
              ? t('room.unmute')
              : t('room.mute')}
          pressed={rtc.mic === 'on' && !rtc.muted}
          onclick={() => (rtc.mic === 'on' ? rtc.setMuted(!rtc.muted) : rtc.micOn())}
        >
          {#if rtc.mic === 'on' && !rtc.muted}<Mic size={20} />{:else}<MicOff size={20} />{/if}
        </IconButton>{/if}
    {/if}
    {#each rtc.peers as p (p.id)}
      <span
        class={['p', { wait: p.state !== 'connected', silent: !p.audible }]}
        role="img"
        aria-label={say(p)}
        title={say(p)}
      >
        <span class="face" style:--l={p.level}>
          <Avatar profile={p.profile} {size} />{#if p.muted}<i class="tag">
              <MicOff size={12} />
            </i>{:else if p.source === 'phone'}<i class="tag">
              <Smartphone size={12} />
            </i>{:else if p.quality === 'poor' || p.quality === 'fair'}<i class={['tag', p.quality]}
            ></i>{/if}
        </span>
        {#if names}<small class="cut">{p.profile?.name}</small><small class="num dim">
            {note(p)}
          </small>{/if}
      </span>
    {/each}
    {#if rtc.blocked}<button type="button" class="sound" onclick={() => rtc.resume()}>
        <Volume2 size={18} />{t('room.sound_enable')}
      </button>{/if}
    {#if rtc.asked}<button
        type="button"
        class="sound"
        onclick={() => {
          rtc.setMuted(false);
          if (rtc.mic !== 'on') void rtc.micOn();
        }}
      >
        <Mic size={18} />{t('room.asked')}
      </button>{/if}
  </div>
{/if}

<style>
  .strip {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 14px;
  }
  .names {
    align-items: flex-start;
    gap: 18px;
  }
  .p {
    display: grid;
    justify-items: center;
    gap: 2px;
  }
  .names .p {
    width: 72px;
  }
  small {
    font-size: 14px;
    max-width: 100%;
  }
  .names small:first-of-type {
    margin-top: 6px;
  }
  .face {
    position: relative;
    display: block;
    border-radius: 50%;
    box-shadow: 0 0 0 calc(2px + 4px * var(--l))
      color-mix(in srgb, var(--good) calc(var(--l) * 160%), transparent);
    transition: box-shadow 0.09s linear;
  }
  .wait .face {
    opacity: 0.4;
  }
  .silent .face {
    filter: grayscale(1) brightness(0.7);
  }
  .tag {
    position: absolute;
    right: -3px;
    bottom: -3px;
    display: grid;
    place-items: center;
    min-width: 12px;
    min-height: 12px;
    padding: 3px;
    border-radius: 50%;
    background: #26262c;
    color: #fff;
  }
  .fair {
    background: var(--warn);
  }
  .poor {
    background: var(--bad);
  }
  .sound {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 44px;
    padding: 0 16px;
    border-radius: 99px;
    background: var(--accent);
    color: var(--on-accent);
    font-weight: 700;
  }
</style>
