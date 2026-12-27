<script lang="ts">
  import type { Room, RoomMode } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { performers } from '@/lib/rtc';
  import { room as state } from '@/lib/state/room.svelte';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import { party } from '../remote/party.svelte';
  import Sortable from '../remote/Sortable.svelte';
  import { chainDelays, serverIndex } from './order';

  let { room, admin }: { room: Room; admin: boolean } = $props();
  const MODES = ['together', 'turns', 'split', 'chain'] as const satisfies RoomMode[],
    name = $props.id(),
    list = $derived(performers(room)),
    delays = $derived(chainDelays(list)),
    mine = $derived(list.find((m) => m.id === state.memberId));
</script>

<h2 id="{name}-h">{t('room.mode')}</h2>
<div role="radiogroup" aria-labelledby="{name}-h" class="modes">
  {#each MODES as m (m)}{#if m === 'turns'}<h3 class="more">{t('room.modes_more')}</h3>{/if}<label
      class={{ on: room.mode === m, off: !admin }}
    >
      <input
        type="radio"
        {name}
        value={m}
        checked={room.mode === m}
        disabled={!admin}
        onchange={() => state.send({ type: 'set_mode', mode: m })}
      /><span><b>{t(`room.modes.${m}`)}</b><small>{t(`room.mode_hint.${m}`)}</small></span>
    </label>{/each}
</div>
{#if !admin}<p class="dim note">{t('room.mode_host_only')}</p>{/if}

{#if room.mode === 'chain'}
  <div class="order">
    <h3>{t('room.order')}</h3>
    <p class="dim">
      {admin
        ? t('room.order_hint')
        : !mine
          ? t('room.order_host')
          : t(party.can.order(mine) ? 'room.order_host_only' : 'room.order_wait')}
    </p>
    {#if list.length}
      <Sortable
        items={list}
        label={(m) => t('room.move', { name: m.profile?.name ?? '' })}
        canMove={(m) => list.length > 1 && party.can.order(m)}
        onmove={(m, to) =>
          state.send({
            type: 'set_member',
            member_id: m.id,
            mic: null,
            order: serverIndex(room, m.id, to),
            latency_ms: null,
          })}
      >
        {#snippet row(m, i)}<span class="n num">{i + 1}</span><Avatar
            profile={m.profile}
            size={36}
          /><b class="cut">{m.profile?.name}</b><span class="dim num">
            {i ? t('room.order_delay', { ms: Math.round(delays[i]) }) : t('room.order_lead')}
          </span>{/snippet}
      </Sortable>
    {:else}<p>{t('room.no_singers')}</p>{/if}
  </div>
{/if}

<style>
  .modes {
    margin-top: 6px;
  }
  label {
    display: flex;
    align-items: flex-start;
    gap: 14px;
    padding: 11px 0;
    cursor: pointer;
  }
  .off {
    cursor: default;
  }
  .off:not(.on) {
    opacity: 0.55;
  }
  label b,
  label small {
    display: block;
  }
  small {
    color: var(--ink-2);
    font-size: var(--t-sm);
    max-width: 52ch;
  }
  input {
    appearance: none;
    flex: none;
    width: 22px;
    height: 22px;
    margin: 2px 0 0;
    border: 2px solid var(--fill-3);
    border-radius: 50%;
    cursor: inherit;
  }
  input:checked {
    border: 7px solid var(--accent);
  }
  input:focus-visible {
    border-radius: 50%;
  }
  .more {
    margin-top: 14px;
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  .note {
    font-size: var(--t-sm);
    margin-top: 4px;
  }
  .order {
    margin-top: 28px;
  }
  h3 {
    font-size: var(--t);
    font-weight: 700;
  }
  .order p {
    font-size: var(--t-sm);
    margin-bottom: 4px;
  }
  .n {
    width: 20px;
    color: var(--ink-3);
    text-align: right;
  }
  .order b {
    flex: 1;
  }
</style>
