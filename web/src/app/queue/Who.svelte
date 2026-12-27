<script lang="ts">
  import { Check, Pencil } from '@lucide/svelte';
  import type { Profile, SingerSlot } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import { guests } from './guests.svelte';
  import GuestTools from './GuestTools.svelte';
  import { peopleOf, toggleSinger } from './queue';

  /**
   * Choose who sings. Tap a name to add, tap again to remove, keeping at least one. `max` is the
   * limit; with several people, the color before each name is theirs on the stage.
   */
  let {
    singers,
    max,
    disabled = false,
    keep = false,
    onchange,
  }: {
    singers: SingerSlot[];
    max: number;
    disabled?: boolean;
    /** Removing someone from a relay leaves the others' lines unchanged */
    keep?: boolean;
    onchange: (s: SingerSlot[]) => void;
  } = $props();
  let editing = $state<Profile | null>(null);
  const people = $derived(peopleOf(room.room, singers, guests.allowed ? guests.list : [])),
    full = $derived(singers.filter((s) => s.profile).length >= max);
  function pick(p: Profile, member: string | null) {
    const next = toggleSinger(
      $state.snapshot(singers) as SingerSlot[],
      $state.snapshot(p) as Profile,
      member,
      max,
      keep,
    );
    if (next) onchange(next);
  }
</script>

<ul>
  {#each people as x (x.p.id)}{const s = $derived(singers.find((y) => y.profile?.id === x.p.id))}
    <li>
      <button
        type="button"
        class={{ on: !!s }}
        aria-pressed={!!s}
        disabled={!s && full}
        onclick={() => pick(x.p, x.member)}
      >
        <Avatar profile={x.p} size={28} /><span class="cut">
          {x.p.name}
        </span>{#if s && singers.length > 1}<i
            style:background="var(--{s.part === 'a' ? 'first' : s.part})"
            aria-hidden="true"
          ></i>{:else if s}<Check size={18} />{/if}
      </button>{#if s && guests.has(x.p.id)}<IconButton
          label={t('queue.guest_rename', { name: x.p.name })}
          onclick={() => (editing = editing?.id === x.p.id ? null : x.p)}
        >
          <Pencil />
        </IconButton>{/if}
    </li>{/each}
</ul>
{#if !disabled}<GuestTools bind:editing {full} onadd={(p) => pick(p, null)} />{/if}

<style>
  ul {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 12px;
  }
  li {
    display: flex;
    max-width: 100%;
  }
  li > button[aria-pressed] {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: var(--ctl);
    max-width: 100%;
    padding: 0 16px 0 8px;
    border-radius: 99px;
    background: var(--fill);
    font-weight: 700;
    color: var(--ink-2);
  }
  li > button[aria-pressed]:focus-visible {
    border-radius: 99px;
  }
  li > button[aria-pressed]:hover:enabled {
    background: var(--fill-2);
  }
  li > .on[aria-pressed] {
    background: var(--fill-3);
    color: var(--ink);
  }
  li > button:disabled {
    opacity: 0.45;
  }
  i {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    flex: none;
  }
</style>
