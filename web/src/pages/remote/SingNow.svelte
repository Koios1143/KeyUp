<!--
  "My turn": one tap on your own phone takes over the current song, and the phone's microphone is
  streamed over so you can sing.
-->
<script lang="ts">
  import { Mic, UserPlus } from '@lucide/svelte';
  import type { Part } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { micOf } from '@/lib/state/mic-of';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { tick } from './haptic';
  import { party } from './party.svelte';
  let asking = $state(false);
  const me = $derived(session.me?.profile.id),
    slots = $derived(room.current?.singers ?? []),
    mine = $derived(slots.find((s) => s.profile?.id === me));
  const may = $derived(
    !!me &&
      room.online &&
      room.room?.mode === 'local' &&
      (room.room.phase === 'ready' || room.room.phase === 'singing') &&
      party.can.control &&
      party.can.may('can_sing'),
  );
  const mic = $derived(micOf(room.room, mine));
  function go(replace: Part | null) {
    asking = false;
    tick();
    room.send({ type: 'sing_now', replace });
  }
</script>

{#if mine && mic}<p class="mine" role="status">
    <Mic size={18} aria-hidden="true" />{mic.n
      ? t('remote.sing.yours', { n: mic.n })
      : t('remote.sing.phone')}{#if mic.n && mic.label}<small class="cut">{mic.label}</small>{/if}
  </p>
{:else if may && !mine}
  <div class="act">
    <Button
      onclick={() => {
        if (slots.length > 1) asking = true;
        else go(slots[0]?.part ?? null);
      }}
    >
      <Mic size={20} />{t('remote.sing.now')}
    </Button>{#if slots.length && slots.length < (room.current?.relay ? 8 : 4) && !(room.current?.relay && room.room?.phase === 'singing')}<Button
        variant="ghost"
        onclick={() => go(null)}
      >
        <UserPlus size={20} />{t('remote.sing.join')}
      </Button>{/if}
  </div>
{/if}

<Sheet bind:open={asking} title={t('remote.sing.whose')} center>
  <ul>
    {#each slots as s (s.part)}{const m = $derived(micOf(room.room, s))}
      <li>
        <button type="button" onclick={() => go(s.part)}>
          <Avatar profile={s.profile} size={48} /><span>
            <b class="cut">
              {s.profile?.name ?? t('remote.part', { part: s.part.toUpperCase() })}
            </b>{#if m?.n}<small>{t('stage.mic.singer_n', { n: m.n })}</small>{/if}
          </span>
        </button>
      </li>{/each}
  </ul>
</Sheet>

<style>
  .act {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin: 6px 0 4px;
  }
  .mine {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 32px;
    font-weight: 700;
    font-size: var(--t-sm);
  }
  .mine > :global(svg) {
    flex: none;
  }
  small {
    color: var(--ink-2);
    font-weight: 500;
    font-size: var(--t-xs);
    min-width: 0;
  }
  li button {
    display: flex;
    align-items: center;
    gap: 16px;
    width: 100%;
    min-height: 68px;
    text-align: left;
  }
  li span {
    min-width: 0;
  }
  b,
  li small {
    display: block;
  }
  b {
    font-size: var(--t-lg);
  }
</style>
