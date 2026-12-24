<script lang="ts">
  import { Pencil } from '@lucide/svelte';
  import type { Profile, SingerSlot } from '@/lib/api/types';
  import { guests } from '@/app/queue/guests.svelte';
  import GuestTools from '@/app/queue/GuestTools.svelte';
  import { toggleSinger } from '@/app/queue/queue';
  import SharedMic from '@/app/queue/SharedMic.svelte';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import { tick } from './haptic';

  /** 指定目前這首歌由誰演唱。依選取順序分配分部。 */
  const people = $derived.by(() => { const seen = new Map<string, { profile: Profile; member: string }>(); for (const m of room.room?.members ?? []) if (m.connected && m.profile && !seen.has(m.profile.id)) seen.set(m.profile.id, { profile: m.profile, member: m.id }); for (const s of room.current?.singers ?? []) if (s.profile && !seen.has(s.profile.id)) seen.set(s.profile.id, { profile: s.profile, member: s.member_id ?? '' }); if (guests.allowed) for (const p of guests.list) if (!seen.has(p.id)) seen.set(p.id, { profile: p, member: '' }); return [...seen.values()]; });
  let editing = $state<Profile | null>(null);
  const slot = (id: string) => room.current?.singers.find((s) => s.profile?.id === id);
  function set(singers: SingerSlot[]) { const cur = room.current; if (!cur) return; tick(); room.send({ type: 'update_item', item_id: cur.id, key: null, rate: null, scoring: null, singers }); }
  function toggle(p: Profile, member: string) { const next = toggleSinger($state.snapshot(room.current?.singers ?? []) as SingerSlot[], $state.snapshot(p) as Profile, member || null); if (next) set(next); }
</script>

<p class="dim">{t('remote.singers_hint')}</p>
<ul>{#each people as p (p.profile.id)}{const s = $derived(slot(p.profile.id))}<li><button type="button" role="checkbox" aria-checked={!!s} onclick={() => toggle(p.profile, p.member)}><Avatar profile={p.profile} size={44} /><b class="cut">{p.profile.name}</b>{#if s}<span>{t('remote.part', { part: s.part.toUpperCase() })}</span>{/if}<i class={{ on: !!s }} aria-hidden="true"></i></button>{#if s && guests.has(p.profile.id)}<IconButton label={t('queue.guest_rename', { name: p.profile.name })} onclick={() => (editing = editing?.id === p.profile.id ? null : p.profile)}><Pencil /></IconButton>{/if}</li>{/each}</ul>
{#if room.current}<GuestTools bind:editing full={room.current.singers.filter((s) => s.profile).length >= 4} onadd={(p) => toggle(p, '')} /><SharedMic singers={room.current.singers} onchange={set} />{/if}

<style>ul { margin-top: 12px; } li { display: flex; align-items: center; } li > button { min-width: 0; } /* 有人可以改名時，其他列也留同樣的位置，勾選才會對齊 */ ul:has(li > :global(button + button)) li:not(:has(> :global(button + button))) { padding-right: 44px; } button { display: flex; align-items: center; gap: 14px; width: 100%; min-height: 60px; text-align: left; } b { flex: 1; } span { color: var(--ink-2); font-size: var(--t-sm); } i { width: 24px; height: 24px; border-radius: 50%; border: 2px solid var(--fill-3); flex: none; } .on { border: 7px solid var(--accent); }</style>
