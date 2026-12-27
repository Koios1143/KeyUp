<script lang="ts">
  import { ArrowUpToLine, BookmarkPlus, Ellipsis, Lock, LockOpen, Shuffle, Trash2, Undo2, X } from '@lucide/svelte';
  import { onMount, tick } from 'svelte';
  import { api, ApiFail, fileUrl } from '@/lib/api';
  import type { QueueItem } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { mine } from '@/lib/songs/best.svelte';
  import SongLine from '@/lib/songs/SongLine.svelte';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { clock, keyText } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import { spatial } from '@/lib/ui/spatial';
  import Sortable from '@/pages/remote/Sortable.svelte';
  import QueueOrder from '@/pages/settings/QueueOrder.svelte';
  import { hhmm, jobText, span } from './queue/format';
  import History from './queue/History.svelte';
  import Item from './queue/Item.svelte';
  import { levelOf } from '@/pages/remote/permissions';
  import { isMine, leftMs, schedule, singerNames, whyText } from './queue/queue';
  import SaveForm from './queue/SaveForm.svelte';
  import { queue } from './queue/state.svelte';

  let menu = $state(false), root = $state<HTMLElement>(), tab = $state<'waiting' | 'history'>('waiting'), open = $state<string | null>(null), ask = $state<'clear' | 'save' | null>(null), now = $state(Date.now()), left = $state(0);
  const list = $derived(room.queue), cur = $derived(room.room?.phase === 'result' ? null : room.current), can = $derived(queue.can), locked = $derived(room.room?.queue_locked ?? false);
  const plan = $derived(schedule(list, now, left, room.room?.party?.show_result_ms, (room.room?.party?.start_countdown_s ?? 4) * 1000)), item = $derived(open ? list.find((q) => q.id === open) : undefined), at = $derived(item ? list.indexOf(item) : -1), undoable = $derived(!!room.room?.can_undo && room.online && ((!can.reorder && !can.clear) || (!can.view && queue.acted)));
  /** 替房間點的歌：可以唱時才會排入清單。 */
  const coming = $derived(queue.jobs.filter((j) => (j.for_room || j.temporary || j.library_song) && !list.some((q) => q.song.id === j.song_id)));
  const clockTick = () => { now = Date.now(); left = leftMs(room.room, room.position()); };

  /** 評級是自己的成績，只在自己演唱的歌上顯示。 */
  const rankOf = (q: QueueItem) => (isMine(q, session.me?.profile.id) ? mine.rank(q.song.id) : null);
  onMount(() => { mine.want(); clockTick(); const id = setInterval(clockTick, 1000), off = queue.watch(); return () => { clearInterval(id); off(); }; });
  $effect(() => { void [list, cur?.id, room.transport?.playing]; clockTick(); });
  // 設定中的歌已開始播或被刪除時回到清單。
  $effect(() => { if (open && !item) open = null; });

  /** 開始時間放在單首設定裡，清單只寫長度。 */
  const tags = (q: QueueItem) => [q.song.duration_ms > 0 ? clock(q.song.duration_ms) : '', singerNames(q), q.relay ? t('queue.cast.relay') : '', q.key ? t('queue.key_tag', { k: keyText(q.key) }) : '', q.rate !== 1 ? t('queue.rate_tag', { n: Math.round(q.rate * 100) }) : '', q.scoring ? '' : t('queue.no_score_tag')].filter(Boolean);
  async function back() { const id = open; open = null; await tick(); root?.querySelector<HTMLElement>(`[data-item="${id}"]`)?.focus(); }
  function remove(q: QueueItem) { queue.remove(q.id); open = null; toast(t('queue.removed', { title: q.song.title })); }
  /** 只有擁有者能改設定。伺服器會立刻重排，可以復原。 */
  async function order(fair_queue: boolean) {
    try { await api.patchSettings({ party: { fair_queue } }); queue.acted = true; if (room.room?.party) room.room.party.fair_queue = fair_queue; } catch (e) { toast(t(`error.${e instanceof ApiFail ? e.code : 'internal'}`), 'bad'); }
  }
  const move = spatial(() => root);
  function onkeydown(e: KeyboardEvent) {
    // 先關閉面板內的設定或確認，再關閉整個面板。
    if (e.key === 'Escape' && (item || ask) && document.querySelectorAll('dialog[open]').length <= 1) { e.preventDefault(); if (item) void back(); else ask = null; return; }
    move(e);
  }
</script>

<svelte:window {onkeydown} />

<div class="queue" bind:this={root}>
  {#if item}
    <Item q={item} index={at} start={plan.starts[item.id]} onback={back} onremove={() => remove(item)} />
  {:else}
    <Segmented bind:value={tab} label={t('queue.tabs')} options={[{ value: 'waiting', label: t('queue.waiting') }, { value: 'history', label: t('queue.history') }]} onchange={() => (ask = null)} />
    {#if tab === 'history'}<div class="hist"><History /></div>
    {:else}
      <div class="bar">
        <p class="num">{#if list.length}<b>{t('queue.total', { n: list.length, t: span(plan.total) })}</b><small>{t('queue.ends', { t: hhmm(plan.end) })}</small>{/if}</p>
        <IconButton label={t('queue.undo')} disabled={!undoable} onclick={() => queue.undo()}><Undo2 size={21} /></IconButton>
        {#if !can.reorder}<IconButton label={t('queue.shuffle')} disabled={list.length < 2} onclick={() => room.send({ type: 'shuffle_queue' })}><Shuffle size={21} /></IconButton>{/if}
        {#if !can.save || !can.lock || !can.clear || session.isOwner}<IconButton label={t('queue.more')} onclick={() => (menu = true)}><Ellipsis size={21} /></IconButton>{/if}
      </div>
      {#if ask === 'clear' && list.length}
        <div class="ask" role="alertdialog" aria-label={t('queue.clear')}><p><b>{t('queue.clear_q', { n: list.length })}</b><small>{t('queue.clear_h')}</small></p><Button variant="danger" onclick={() => { queue.acted = true; room.send({ type: 'clear_queue' }); ask = null; }}>{t('queue.clear')}</Button><Button variant="ghost" onclick={() => (ask = null)}>{t('common.cancel')}</Button></div>
      {:else if ask === 'save'}<SaveForm history={false} onclose={() => (ask = null)} />{/if}
      {#if locked}<p class="note"><Lock size={18} /><span><b>{t('queue.locked')}</b>{can.add ? t('queue.locked_guest') : t(levelOf(room.room, 'can_lock') === 'owner' ? 'queue.locked_owner' : 'queue.locked_member')}</span>{#if !can.lock}<Button variant="ghost" onclick={() => room.send({ type: 'lock_queue', on: false })}>{t('queue.unlock')}</Button>{/if}</p>{/if}
      {#if can.view}<p class="note">{whyText(can.view, room.room)}</p>{/if}

      {#if cur}<div class="now"><SongLine song={cur.song} rank={rankOf(cur)} length={false} note={[room.room?.phase === 'ready' ? t('queue.ready') : room.transport?.playing ? t('queue.now') : t('queue.paused'), singerNames(cur), t('queue.left', { t: clock(left) })].filter(Boolean).join(t('common.sep.comma'))} /></div>{/if}
      {#if list.length}
        <Sortable items={list} label={(q) => t('remote.move', { title: q.song.title })} canMove={() => !can.reorder && list.length > 1} onmove={(q, to) => queue.move(q.id, to)} canRemove={(q) => !can.remove(q)} onremove={remove}>
          {#snippet row(q, i)}{const job = $derived(queue.jobOf(q.song.id))}
            <button type="button" class="open" data-item={q.id} aria-label="{t('queue.open_item', { title: q.song.title })}{t('common.sep.comma')}{tags(q).join(t('common.sep.comma'))}" onclick={() => (open = q.id)}>
              <SongLine song={q.song} rank={rankOf(q)} note={tags(q).join(t('common.sep.comma'))} length={false}>{#if job || !q.song.readiness.playable}<small class="job num">{job ? jobText(job) : t('queue.processing')}{#if job}<i style:--p={job.progress}></i>{/if}</small>{/if}</SongLine>
            </button>
            {#if !can.reorder && i > 0}<span class="wide"><IconButton label="{t('queue.play_next')}{t('common.sep.colon')}{q.song.title}" onclick={() => queue.move(q.id, 0)}><ArrowUpToLine size={20} /></IconButton></span>{:else if !can.reorder && list.length > 1}<span class="wide hold"></span>{/if}
            {#if !can.remove(q)}<span class="wide"><IconButton label="{t('queue.remove')}{t('common.sep.colon')}{q.song.title}" onclick={() => remove(q)}><X size={20} /></IconButton></span>{/if}
            <span class="slim"><IconButton label={t('queue.open_item', { title: q.song.title })} onclick={() => (open = q.id)}><Ellipsis size={20} /></IconButton></span>
          {/snippet}
        </Sortable>
      {:else if !coming.length}<div class="none"><b>{t('queue.empty')}</b><p class="dim">{t('queue.empty_hint')}</p><Button href="/">{t('queue.to_songs')}</Button></div>{/if}

      {#if coming.length}
        <h3 class={{ first: !list.length }}>{t('queue.processing')}</h3><p class="dim hint">{t('queue.joining')}</p>
        <ul>{#each coming as j (j.id)}<li>{#if j.thumbnail}<img src={/^(data|https?):/.test(j.thumbnail) ? j.thumbnail : fileUrl(j.song_id ?? '', j.thumbnail)} alt="" referrerpolicy="no-referrer" />{:else}<span class="ph"></span>{/if}<span class="txt"><b class="cut">{j.title}</b><small class="job num">{jobText(j)}<i style:--p={j.progress}></i></small></span></li>{/each}</ul>
      {/if}
    {/if}
  {/if}
</div>

<Sheet bind:open={menu} title={t('common.queue')} center><div class="menu">
  {#if !can.save}<Button variant="ghost" disabled={!list.length} onclick={() => { menu = false; ask = 'save'; }}><BookmarkPlus size={20} />{t('queue.save_as')}</Button>{/if}
  {#if !can.lock}
    <Button variant="ghost" onclick={() => { menu = false; room.send({ type: 'lock_queue', on: !locked }); }}>{#if locked}<LockOpen size={20} />{:else}<Lock size={20} />{/if}{t(locked ? 'queue.unlock' : 'queue.lock')}</Button>
  {/if}
  {#if !can.clear}
    <Button variant="ghost" disabled={!list.length} onclick={() => { menu = false; ask = 'clear'; }}><Trash2 size={20} />{t('queue.clear')}</Button>
  {/if}
  {#if session.isOwner && room.room?.party}<div class="order"><b>{t('settings.items.fair_queue.l')}</b><QueueOrder fair={room.room.party.fair_queue} onchange={order} /></div>{/if}
</div></Sheet>

<style>
  .menu { display: grid; justify-items: start; margin-left: -20px; } .order { display: grid; gap: 8px; margin: 12px 0 0 20px; padding-top: 16px; border-top: 1px solid var(--line); justify-self: stretch; }
  .queue { min-height: 40vh; } .hist { margin-top: 16px; } b { font-weight: 700; } small { font-size: var(--t-xs); color: var(--ink-2); }
  .bar { display: flex; align-items: center; margin: 12px -10px 6px 0; min-height: var(--ctl); } .bar p { flex: 1; } .bar b, .bar small { display: block; line-height: 1.4; } .bar b { font-size: var(--t-sm); }
  .ask { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 12px 0; } .ask p { flex: 1 1 200px; } .ask small { display: block; }
  .note { display: flex; align-items: center; gap: 12px; padding: 8px 0; font-size: var(--t-sm); color: var(--ink-2); } .note span { flex: 1; } .note b { display: block; color: var(--ink); } .note :global(svg) { flex: none; }
  .now { display: flex; align-items: center; gap: 12px; padding: 10px 0 14px; margin-bottom: 6px; border-bottom: 1px solid var(--line); }
  .open { flex: 1; display: flex; align-items: center; gap: 12px; text-align: left; min-height: 52px; } .open:hover :global(.txt > b) { text-decoration: underline; text-underline-offset: 4px; text-decoration-thickness: 1px; }
  .txt { flex: 1; } .txt b, .txt small { display: block; } .job { position: relative; padding-bottom: 5px; } .job i { position: absolute; left: 0; bottom: 0; width: 100%; height: 2px; border-radius: 1px; background: linear-gradient(90deg, var(--ink) calc(var(--p) * 100%), var(--fill-2) 0); }
  .hold { flex: none; width: var(--ctl); }
  .queue :global(.in) { gap: 6px; } .queue :global(.grip) { margin-right: 2px; }
  h3 { margin-top: 24px; padding-top: 18px; border-top: 1px solid var(--line); font-size: var(--t); } h3.first { margin-top: 0; padding-top: 6px; border: 0; } .hint { font-size: var(--t-sm); } li { display: flex; align-items: center; gap: 12px; padding: 8px 0; } img, .ph { width: 48px; height: 48px; border-radius: var(--radius); object-fit: cover; background: var(--fill-2); flex: none; }
  .none { display: grid; justify-items: center; gap: 4px; padding: 48px 0; text-align: center; } .none :global(.b) { margin-top: 14px; }
  @media (max-width: 759px) { .wide { display: none; } .queue { min-height: 62dvh; } }
</style>
