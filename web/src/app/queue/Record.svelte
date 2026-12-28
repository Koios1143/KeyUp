<!--
  Whether to record this song. Everyone can see it; anyone who does not want to be recorded just
  taps their own name.
-->
<script lang="ts">
  import { Mic, MicOff } from '@lucide/svelte';
  import { api, type QueueItem } from '@/lib/api';
  import { errorText } from '@/lib/api/error';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import { mayRecord } from './queue';
  import { queue } from './state.svelte';

  let { item }: { item: QueueItem } = $props();
  const people = $derived(item.singers.flatMap((s) => (s.profile ? [s.profile] : []))),
    host = $derived(session.info?.features.recording !== false),
    fixed = $derived(!!queue.can.edit(item)),
    me = $derived(session.me?.profile.id);
  let busy = $state(false);
  async function set(on: boolean) {
    if (on && !host) {
      busy = true;
      try {
        await api.patchSettings({ features: { recording: true } });
      } catch (e) {
        toast(errorText(e), 'bad');
        busy = false;
        return;
      }
      busy = false;
    }
    room.send({ type: 'set_record', item_id: item.id, on });
  }
  function person(id: string, name: string, on: boolean) {
    if (!mayRecord(room.room, room.memberId, item, id, me, on, fixed)) {
      toast(t(on ? 'queue.record.only_self' : 'queue.record.not_yours', { name }), 'bad');
      return;
    }
    room.send({ type: 'set_record', item_id: item.id, on, profile_id: id });
  }
</script>

{#if people.length && (!item.song.temporary || room.room?.party?.keep_requests)}
  <Toggle
    label={t('queue.record.label')}
    hint={!host
      ? t(session.isOwner ? 'queue.record.host_off_owner' : 'queue.record.host_off')
      : t(
          !item.record
            ? 'queue.record.off'
            : people.every((p) => item.unrecorded.includes(p.id))
              ? 'queue.record.nobody'
              : people.length > 1
                ? 'queue.record.on'
                : 'queue.record.on_one',
        )}
    checked={item.record && host}
    disabled={busy || fixed || (!host && !session.isOwner)}
    onchange={set}
  />
  {#if item.record && host}<ul>
      {#each people as p (p.id)}{const no = $derived(item.unrecorded.includes(p.id))}
        <li>
          <button
            type="button"
            class={{ no }}
            aria-pressed={!no}
            aria-label={t(no ? 'queue.record.name_no' : 'queue.record.name_yes', { name: p.name })}
            onclick={() => person(p.id, p.name, no)}
          >
            {#if no}<MicOff size={18} />{:else}<Mic size={18} />{/if}<span class="cut">
              {p.name}
            </span>
          </button>
        </li>{/each}
    </ul>{/if}
{/if}

<style>
  ul {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-bottom: 8px;
  }
  li {
    max-width: 100%;
  }
  button {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: var(--ctl);
    max-width: 100%;
    padding: 0 16px 0 12px;
    border-radius: 99px;
    background: var(--fill-2);
    font-weight: 700;
  }
  button:hover {
    background: var(--fill-3);
  }
  .no {
    background: var(--fill);
    color: var(--ink-2);
  }
  .no span {
    text-decoration: line-through;
  }
</style>
