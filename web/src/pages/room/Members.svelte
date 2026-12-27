<script lang="ts">
  import { Crown, Mic, MicOff, Signal, SignalLow, SignalMedium, UserMinus } from '@lucide/svelte';
  import type { Member, Room } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { rtc } from '@/lib/rtc';
  import type { Quality } from '@/lib/rtc/stats';
  import { room as joined } from '@/lib/state/room.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import { approve } from '@/app/account.svelte';
  import { session } from '@/lib/state/session.svelte';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import { party } from '../remote/party.svelte';
  import Ask from './Ask.svelte';

  let { room, online, admin }: { room: Room; online: boolean; admin: boolean } = $props();
  const list = $derived(
      [...room.members].sort(
        (a, b) => Number(b.connected) - Number(a.connected) || a.order - b.order,
      ),
    ),
    here = $derived(room.members.filter((m) => m.connected).length);
  const name = (m: Member) => m.profile?.name ?? t(`room.kind.${m.kind}`),
    peer = (m: Member) => rtc.peers.find((p) => p.id === m.id);
  const ms = (m: Member) => peer(m)?.latencyMs ?? m.latency_ms ?? null;
  const q = (m: Member): Quality | null => {
    const p = peer(m);
    if (p) return p.quality;
    const l = m.latency_ms;
    return l == null ? null : l > 250 ? 'poor' : l > 130 ? 'fair' : 'good';
  };
  const phone = (m: Member) => room.phone_mics.find((p) => p.member_id === m.id);
  const live = (m: Member) =>
    phone(m)
      ? !phone(m)!.muted
      : m.mic && !(m.id === joined.memberId ? rtc.use.call && rtc.muted : peer(m)?.muted);
  /**
   * Muting is enforced by the server. Turning a microphone on can only be requested; the person has
   * to do it.
   */
  function mic(m: Member) {
    const ph = phone(m),
      on = live(m);
    if (ph) {
      joined.send({ type: 'set_phone_mic', mic_id: ph.mic_id, speaker: null, muted: on });
      toast(t(on ? 'room.asked_mute' : 'room.undone_mute', { name: name(m) }));
    } else if (on) {
      joined.send({
        type: 'set_member',
        member_id: m.id,
        mic: false,
        order: null,
        latency_ms: null,
      });
      toast(t('room.asked_mute', { name: name(m) }));
    } else {
      rtc.askUnmute(m.id);
      toast(t('room.asked_unmute'));
    }
  }
  let out = $state<Member | null>(null),
    open = $state(false);
  function remove(m: Member) {
    joined.send({ type: 'remove_member', member_id: m.id });
    toast(t('room.removed', { name: name(m) }));
  }
</script>

<h2>{t('room.members')}<small class="dim num">{t('room.members_count', { n: here })}</small></h2>
<ul>
  {#each list as m (m.id)}{const qual = $derived(q(m))}{const p = $derived(peer(m))}
    <li class={{ away: !m.connected }}>
      <Avatar profile={m.profile} size={44} />
      <span class="who">
        <b>
          <span class="cut">{name(m)}</span>{#if m.id === joined.memberId}<em>
              {t('room.you')}
            </em>{/if}{#if m.id === room.host && online}<Crown
              size={16}
              aria-label={t('room.host')}
            />{/if}
        </b>
        <small class="num">
          {#if m.profile?.pending}{t('settings.users.waiting')}{t(
              'common.sep.comma',
            )}{/if}{#if !m.connected}{t('room.away')}{:else}{t(
              `room.kind.${m.kind}`,
            )}{#if ms(m) !== null}{t('common.sep.comma')}{t('room.latency', {
                ms: Math.round(ms(m)!),
              })}{/if}{#if p?.relay}{t('common.sep.comma')}{t('room.relay')}{/if}{/if}
        </small>
      </span>
      {#if m.connected && qual}<span class={['sig', qual]} title={t(`room.quality.${qual}`)}>
          {#if qual === 'poor'}<SignalLow size={20} />{:else if qual === 'good'}<Signal
              size={20}
            />{:else}<SignalMedium size={20} />{/if}<span class="sr">
            {t(`room.quality.${qual}`)}
          </span>
        </span>{/if}
      {#if m.connected && (online || m.mic || phone(m))}
        {#if admin && m.id !== joined.memberId && m.kind !== 'viewer' && (online || live(m) || phone(m))}<IconButton
            label={t(live(m) ? 'room.ask_mute' : phone(m) ? 'room.undo_mute' : 'room.ask_unmute', {
              name: name(m),
            })}
            onclick={() => mic(m)}
          >
            {#if live(m)}<Mic size={20} />{:else}<MicOff size={20} />{/if}
          </IconButton>
        {:else}<span class="mic" title={live(m) ? t('room.mic_on') : t('room.mic_off')}>
            {#if live(m)}<Mic size={20} />{:else}<MicOff size={20} />{/if}<span class="sr">
              {live(m) ? t('room.mic_on') : t('room.mic_off')}
            </span>
          </span>{/if}
      {/if}
      {#if m.profile?.pending && session.isOwner}<Button onclick={() => approve(m.profile!)}>
          {t('settings.users.approve')}
        </Button>{/if}
      {#if party.can.expel(m)}<IconButton
          label={t('room.remove', { name: name(m) })}
          onclick={() => {
            out = m;
            open = true;
          }}
        >
          <UserMinus size={20} />
        </IconButton>{/if}
    </li>
  {/each}
</ul>
{#if out}{const m = $derived(out)}<Ask
    bind:open
    title={t('room.remove_ask', { name: name(m) })}
    hint={t('room.remove_hint')}
    action={t('room.remove_go')}
    onyes={() => remove(m)}
  />{/if}

<style>
  h2 {
    display: flex;
    align-items: baseline;
    gap: 12px;
    margin-bottom: 8px;
  }
  h2 small {
    font-size: var(--t-sm);
    font-weight: 500;
  }
  li {
    display: flex;
    align-items: center;
    gap: 14px;
    min-height: 64px;
  }
  .away {
    opacity: 0.5;
  }
  .who {
    flex: 1;
    min-width: 0;
  }
  .who b {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .who b :global(svg) {
    flex: none;
    color: var(--warn);
  }
  em {
    font-style: normal;
    font-weight: 500;
    font-size: var(--t-xs);
    color: var(--ink-2);
    flex: none;
  }
  .who small {
    display: block;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .mic,
  .sig {
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
    color: var(--ink-2);
    flex: none;
  }
  .sig {
    width: 28px;
  }
  .good {
    color: var(--good);
  }
  .fair {
    color: var(--warn);
  }
  .poor {
    color: var(--bad);
  }
</style>
