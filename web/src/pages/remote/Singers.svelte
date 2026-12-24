<script lang="ts">
  import type { Profile, SingerSlot } from '@/lib/api/types';
  import { toggleSinger } from '@/app/queue/queue';
  import SharedMic from '@/app/queue/SharedMic.svelte';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import { tick } from './haptic';

  /** 指定目前這首歌由誰演唱。依選取順序分配分部。 */
  const people = $derived.by(() => { const seen = new Map<string, { profile: Profile; member: string }>(); for (const m of room.room?.members ?? []) if (m.connected && m.profile && !seen.has(m.profile.id)) seen.set(m.profile.id, { profile: m.profile, member: m.id }); for (const s of room.current?.singers ?? []) if (s.profile && !seen.has(s.profile.id)) seen.set(s.profile.id, { profile: s.profile, member: s.member_id ?? '' }); return [...seen.values()]; });
  const slot = (id: string) => room.current?.singers.find((s) => s.profile?.id === id);
  function set(singers: SingerSlot[]) { const cur = room.current; if (!cur) return; tick(); room.send({ type: 'update_item', item_id: cur.id, key: null, rate: null, chorus_only: null, scoring: null, singers }); }
  function toggle(p: Profile, member: string) { const next = toggleSinger($state.snapshot(room.current?.singers ?? []) as SingerSlot[], $state.snapshot(p) as Profile, member || null); if (next) set(next); }
</script>

<p class="dim">{t('remote.singers_hint')}</p>
<ul>{#each people as p (p.profile.id)}{const s = $derived(slot(p.profile.id))}<li><button type="button" role="checkbox" aria-checked={!!s} onclick={() => toggle(p.profile, p.member)}><Avatar profile={p.profile} size={44} /><b class="cut">{p.profile.name}</b>{#if s}<span>{t('remote.part', { part: s.part.toUpperCase() })}</span>{/if}<i class={{ on: !!s }} aria-hidden="true"></i></button></li>{/each}</ul>
{#if room.current}<SharedMic singers={room.current.singers} onchange={set} />{/if}

<style>ul { margin-top: 12px; } button { display: flex; align-items: center; gap: 14px; width: 100%; min-height: 60px; text-align: left; } b { flex: 1; } span { color: var(--ink-2); font-size: var(--t-sm); } i { width: 24px; height: 24px; border-radius: 50%; border: 2px solid var(--fill-3); flex: none; } .on { border: 7px solid var(--accent); }</style>
