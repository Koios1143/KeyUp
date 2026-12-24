<script lang="ts">
  import { ArrowLeftRight, Pencil } from '@lucide/svelte';
  import type { Profile, SingerSlot } from '@/lib/api/types';
  import { guests } from '@/app/queue/guests.svelte';
  import GuestTools from '@/app/queue/GuestTools.svelte';
  import { putSinger, swapMics, toggleSinger } from '@/app/queue/queue';
  import SharedMic from '@/app/queue/SharedMic.svelte';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import { tick } from './haptic';

  /** 目前這首歌由誰演唱。先選哪一位（預設第一位），再點名字就換人；麥克風留在原本的位置。`onswap`：舞台自己的麥克風由舞台對調。 */
  let { onswap = null }: { onswap?: (() => void) | null } = $props();
  const people = $derived.by(() => { const seen = new Map<string, { profile: Profile; member: string }>(); for (const m of room.room?.members ?? []) if (m.connected && m.profile && !seen.has(m.profile.id)) seen.set(m.profile.id, { profile: m.profile, member: m.id }); for (const s of room.current?.singers ?? []) if (s.profile && !seen.has(s.profile.id)) seen.set(s.profile.id, { profile: s.profile, member: s.member_id ?? '' }); if (guests.allowed) for (const p of guests.list) if (!seen.has(p.id)) seen.set(p.id, { profile: p, member: '' }); return [...seen.values()]; });
  let editing = $state<Profile | null>(null), picked = $state(0);
  const slots = $derived((room.current?.singers ?? []).filter((s) => s.profile)), at = $derived(Math.min(picked, slots.length)), full = $derived(slots.length >= 4);
  const spots = $derived([...slots.map((s, i) => ({ value: String(i), label: s.profile!.name })), ...(full || !slots.length ? [] : [{ value: String(slots.length), label: t('remote.singers_add') }])]);
  const copy = () => $state.snapshot(room.current?.singers ?? []) as SingerSlot[];
  const swap = $derived(onswap ?? (() => { const l = room.room?.mode === 'local' && !room.room.shared_mic ? swapMics(copy(), room.room.mics) : null; return l && (() => set(l)); })());
  function set(singers: SingerSlot[]) { const cur = room.current; if (!cur) return; tick(); room.send({ type: 'update_item', item_id: cur.id, key: null, rate: null, scoring: null, singers }); }
  function put(p: Profile, member: string) { const next = putSinger(copy(), at, $state.snapshot(p) as Profile, member || null, room.room?.mics ?? []); if (next) { picked = at; set(next); } }
  function drop() { const s = slots[at], next = s && toggleSinger(copy(), $state.snapshot(s.profile!) as Profile, null); if (next) { picked = 0; set(next); } }
</script>

<p class="dim">{t('remote.singers_hint')}</p>
{#if spots.length}<div class="who"><Segmented label={t('remote.singers')} value={String(at)} options={spots} onchange={(v) => (picked = Number(v))} /></div>{/if}
<ul role="radiogroup" aria-label={t('remote.singers')}>{#each people as p (p.profile.id)}{const s = $derived(slots.find((x) => x.profile?.id === p.profile.id)), on = $derived(!!s && slots[at] === s)}<li><button type="button" role="radio" aria-checked={on} disabled={!!s && at === slots.length} onclick={() => put(p.profile, p.member)}><Avatar profile={p.profile} size={44} /><b class="cut">{p.profile.name}</b>{#if s && slots.length > 1}<span>{t('remote.part', { part: s.part.toUpperCase() })}</span>{/if}<i class={{ on }} aria-hidden="true"></i></button>{#if s && guests.has(p.profile.id)}<IconButton label={t('queue.guest_rename', { name: p.profile.name })} onclick={() => (editing = editing?.id === p.profile.id ? null : p.profile)}><Pencil /></IconButton>{/if}</li>{/each}</ul>
{#if room.current}
  <GuestTools bind:editing full={full && at === slots.length} onadd={(p) => put(p, '')} />
  {#if slots.length > 1}<div class="act">{#if swap}<Button onclick={swap}><ArrowLeftRight size={20} />{t('remote.swap_mics')}</Button>{/if}{#if slots[at]}<Button variant="ghost" onclick={drop}>{t('remote.singers_drop', { name: slots[at].profile!.name })}</Button>{/if}</div>{/if}
  <SharedMic singers={room.current.singers} onchange={set} />
{/if}

<style>.who { margin-top: 14px; } .act { display: flex; flex-wrap: wrap; gap: 8px; margin: 10px 0; } ul { margin-top: 12px; } li { display: flex; align-items: center; } li > button { min-width: 0; } /* 有人可以改名時，其他列也留同樣的位置，勾選才會對齊 */ ul:has(li > :global(button + button)) li:not(:has(> :global(button + button))) { padding-right: 44px; } button { display: flex; align-items: center; gap: 14px; width: 100%; min-height: 60px; text-align: left; } b { flex: 1; } span { color: var(--ink-2); font-size: var(--t-sm); } i { width: 24px; height: 24px; border-radius: 50%; border: 2px solid var(--fill-3); flex: none; } .on { border: 7px solid var(--accent); } button:disabled { opacity: .45; }</style>
