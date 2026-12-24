<script lang="ts">
  import { ArrowLeft, ArrowUpToLine, BookmarkPlus, Check, Pencil, Play, Trash2 } from '@lucide/svelte';
  import type { ClientMessage, Profile, QueueItem, SingerSlot } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import AddToPlaylist from '@/lib/ui/AddToPlaylist.svelte';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Cover from '@/lib/ui/Cover.svelte';
  import { keyText } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Stepper from '@/lib/ui/Stepper.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import { hhmm } from './format';
  import { guests } from './guests.svelte';
  import GuestTools from './GuestTools.svelte';
  import { canScore, toggleSinger, whyText } from './queue';
  import SharedMic from './SharedMic.svelte';
  import { queue } from './state.svelte';

  /** 單首設定。取代清單顯示在同一個面板內。 */
  let { q, index, start, onback, onremove }: { q: QueueItem; index: number; start?: number; onback: () => void; onremove: () => void } = $props();
  let adding = $state(false), editing = $state<Profile | null>(null), head = $state<HTMLElement>();
  const can = $derived(queue.can), edit = $derived(can.edit(q)), gone = $derived(can.remove(q)), off = $derived(session.info?.features.scoring === false), score = $derived(!off && canScore(q.song));
  /** 相同的原因只說一次。 */
  const why = $derived([...new Set([edit, gone, can.playNow, index > 0 ? can.reorder : null].filter((x) => x !== null))]);
  const people = $derived.by(() => {
    const m = new Map<string, { p: Profile; member: string | null }>();
    for (const x of room.room?.members ?? []) if (x.connected && x.profile && !m.has(x.profile.id)) m.set(x.profile.id, { p: x.profile, member: x.id });
    for (const s of q.singers) if (s.profile && !m.has(s.profile.id)) m.set(s.profile.id, { p: s.profile, member: s.member_id ?? null });
    if (guests.allowed) for (const p of guests.list) if (!m.has(p.id)) m.set(p.id, { p, member: null });
    return [...m.values()];
  });
  type Change = Partial<Omit<Extract<ClientMessage, { type: 'update_item' }>, 'type' | 'item_id'>>;
  const set = (x: Change) => room.send({ type: 'update_item', item_id: q.id, key: null, rate: null, scoring: null, singers: null, ...x });
  function sing(p: Profile, member: string | null) { const next = toggleSinger($state.snapshot(q.singers) as SingerSlot[], $state.snapshot(p) as Profile, member); if (next) set({ singers: next }); }
  $effect(() => { head?.querySelector('button')?.focus({ preventScroll: true }); });
</script>

<div class="top" bind:this={head}><IconButton label={t('common.back')} onclick={onback}><ArrowLeft /></IconButton><h3>{t('queue.settings')}</h3></div>
<div class="song"><Cover song={q.song} size={72} /><div><b>{q.song.title}</b><small>{q.song.artist}</small><small class="num">{[start ? t('queue.at_label', { t: hhmm(start) }) : '', q.requested_by ? t('queue.requested', { name: q.requested_by.name }) : ''].filter(Boolean).join(t('common.sep.comma'))}</small></div></div>

<div class="act">
  <Button disabled={!!can.playNow} onclick={() => { queue.playNow(q.id); onback(); }}><Play size={20} />{t('queue.play_now')}</Button>
  <Button disabled={!!can.reorder || index === 0} onclick={() => { queue.move(q.id, 0); onback(); }}><ArrowUpToLine size={20} />{index === 0 ? t('queue.is_next') : t('queue.play_next')}</Button>
  <Button variant="ghost" onclick={() => (adding = true)}><BookmarkPlus size={20} />{t('playlists.add_to')}</Button>
  <Button variant="ghost" disabled={!!gone} onclick={onremove}><Trash2 size={20} />{t('queue.remove')}</Button>
</div>
{#if why.length}<p class="why">{why.map((w) => whyText(w, room.room)).join('')}</p>{/if}

<fieldset disabled={!!edit}>
  <section>
    <h3>{t('queue.singers')}</h3><p class="dim">{t('queue.singers_hint')}</p>
    <ul>{#each people as x (x.p.id)}{const s = $derived(q.singers.find((y) => y.profile?.id === x.p.id))}
      <li><button type="button" class={{ on: !!s }} aria-pressed={!!s} onclick={() => sing(x.p, x.member)}><Avatar profile={x.p} size={28} /><span class="cut">{x.p.name}</span>{#if s && q.singers.length > 1}<small>{t('queue.part', { part: s.part.toUpperCase() })}</small>{:else if s}<Check size={18} />{/if}</button>{#if s && guests.has(x.p.id)}<IconButton label={t('queue.guest_rename', { name: x.p.name })} onclick={() => (editing = editing?.id === x.p.id ? null : x.p)}><Pencil /></IconButton>{/if}</li>{/each}</ul>
    {#if !edit}<GuestTools bind:editing full={q.singers.filter((s) => s.profile).length >= 4} onadd={(p) => sing(p, null)} />{/if}
    <SharedMic singers={q.singers} disabled={!!edit} onchange={(singers) => set({ singers })} />
  </section>
  <section class="tune">
    <div><b>{t('common.key')}</b><Stepper value={q.key} min={-12} max={12} label={t('common.key')} format={keyText} onchange={(key) => set({ key })} /></div>
    <div><b>{t('common.rate')}</b><Stepper value={q.rate} min={0.5} max={1.5} step={0.05} label={t('common.rate')} format={(v) => `${Math.round(v * 100)}%`} onchange={(rate) => set({ rate })} /></div>
    <Toggle checked={q.scoring && score} disabled={!score || !!edit} label={t('queue.scoring')} hint={score ? t('queue.scoring_hint') : off ? t('queue.scoring_off') : q.song.mode === 'simple' ? t('queue.simple') : t('queue.no_melody')} onchange={(scoring) => set({ scoring })} />
  </section>
</fieldset>
<AddToPlaylist bind:open={adding} songs={[q.song]} key={q.key || null} />

<style>
  .top { display: flex; align-items: center; gap: 6px; margin-left: -10px; } h3 { font-size: var(--t); font-weight: 700; } .song { display: flex; align-items: center; gap: 16px; margin: 10px 0 18px; } .song b { display: block; font-size: var(--t-lg); line-height: 1.3; overflow-wrap: anywhere; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; } small { display: block; font-size: var(--t-xs); color: var(--ink-2); }
  .act { display: flex; flex-wrap: wrap; gap: 8px; } .why { margin-top: 12px; font-size: var(--t-sm); color: var(--warn); }
  fieldset { border: 0; margin: 0; padding: 0; } fieldset:disabled { opacity: .5; } section { margin-top: 24px; padding-top: 18px; border-top: 1px solid var(--line); } section p { font-size: var(--t-sm); }
  ul { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 12px; } li { display: flex; max-width: 100%; } li > button[aria-pressed] { display: flex; align-items: center; gap: 10px; min-height: var(--ctl); max-width: 100%; padding: 0 16px 0 8px; border-radius: 99px; background: var(--fill); font-weight: 700; color: var(--ink-2); } li > button[aria-pressed]:focus-visible { border-radius: 99px; } li > button[aria-pressed]:hover:enabled { background: var(--fill-2); } li > .on[aria-pressed] { background: var(--fill-3); color: var(--ink); }
  .tune > div { display: flex; align-items: center; justify-content: space-between; padding: 6px 0; }
</style>
