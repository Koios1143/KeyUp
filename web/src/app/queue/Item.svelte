<script lang="ts">
  import { ArrowLeft, ArrowUpToLine, BookmarkPlus, FileMusic, Play, Trash2 } from '@lucide/svelte';
  import type { ClientMessage, QueueItem, SingerSlot } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { isTogether } from '@/lib/rtc/delays';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import AddToPlaylist from '@/lib/ui/AddToPlaylist.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Cover from '@/lib/ui/Cover.svelte';
  import { keyText } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Stepper from '@/lib/ui/Stepper.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import { mayKeep } from '@/pages/import/keep';
  import { picker } from '../lyrics/picker.svelte';
  import { hhmm } from './format';
  import { rememberCast } from './last';
  import { canScore, maxSingers, whyText } from './queue';
  import ReactionToggle from './ReactionToggle.svelte';
  import Record from './Record.svelte';
  import Relay from './Relay.svelte';
  import SharedMic from './SharedMic.svelte';
  import KeepToggle from './KeepToggle.svelte';
  import { queue } from './state.svelte';
  import Who from './Who.svelte';

  /** Settings for one song. Shown in the same panel in place of the queue. */
  let {
    q,
    index,
    start,
    onback,
    onremove,
  }: { q: QueueItem; index: number; start?: number; onback: () => void; onremove: () => void } =
    $props();
  let adding = $state(false),
    head = $state<HTMLElement>();
  const can = $derived(queue.can),
    edit = $derived(can.edit(q)),
    gone = $derived(can.remove(q)),
    off = $derived(session.info?.features.scoring === false),
    score = $derived(!off && canScore(q.song));
  /** Say each identical reason only once. */
  const why = $derived([
    ...new Set([edit, gone, can.playNow, index > 0 ? can.reorder : null].filter((x) => x !== null)),
  ]);
  type Change = Partial<Omit<Extract<ClientMessage, { type: 'update_item' }>, 'type' | 'item_id'>>;
  const set = (x: Change) =>
    room.send({
      type: 'update_item',
      item_id: q.id,
      key: null,
      rate: null,
      scoring: null,
      singers: null,
      ...x,
    });
  const cast = (singers: SingerSlot[]) => {
    rememberCast(singers, q.relay);
    set({ singers });
  };
  $effect(() => {
    head?.querySelector('button')?.focus({ preventScroll: true });
  });
</script>

<div class="top" bind:this={head}>
  <IconButton label={t('common.back')} onclick={onback}><ArrowLeft /></IconButton>
  <h3>{t('queue.settings')}</h3>
</div>
<div class="song">
  <Cover song={queue.songOf(q)} size={72} />
  <div>
    <b>{q.song.title}</b><small>{q.song.artist}</small><small class="num">
      {[
        start ? t('queue.at_label', { t: hhmm(start) }) : '',
        q.requested_by ? t('queue.requested', { name: q.requested_by.name }) : '',
      ]
        .filter(Boolean)
        .join(t('common.sep.comma'))}
    </small>
  </div>
</div>

<div class="act">
  <Button
    disabled={!!can.playNow || !!q.job_id}
    onclick={() => {
      queue.playNow(q.id);
      onback();
    }}
  >
    <Play size={20} />{t('queue.play_now')}
  </Button>
  <Button
    disabled={!!can.reorder || index === 0}
    onclick={() => {
      queue.move(q.id, 0);
      onback();
    }}
  >
    <ArrowUpToLine size={20} />{index === 0 ? t('queue.is_next') : t('queue.play_next')}
  </Button>
  {#if !q.job_id && !can.view}<Button variant="ghost" onclick={() => picker.open(q.song)}>
      <FileMusic size={20} />{t('order.lyrics.title')}
    </Button>{/if}
  <Button variant="ghost" disabled={!!q.job_id} onclick={() => (adding = true)}>
    <BookmarkPlus size={20} />{t('playlists.add_to')}
  </Button>
  <Button variant="ghost" disabled={!!gone} onclick={onremove}>
    <Trash2 size={20} />{t('queue.remove')}
  </Button>
</div>
{#if mayKeep(q.song) && !room.room?.party?.keep_requests}<div class="keep">
    <KeepToggle {q} />
  </div>{/if}
{#if why.length}<p class="why">{why.map((w) => whyText(w, room.room)).join('')}</p>{/if}

<fieldset disabled={!!edit}>
  <section>
    {#if !isTogether(room.room)}<h3>{t('queue.singers')}</h3>
      <p class="dim">{t('queue.cast.max', { n: maxSingers(!!q.relay) })}</p>
      <Who
        singers={q.singers}
        max={maxSingers(!!q.relay)}
        disabled={!!edit}
        keep={!!q.relay}
        onchange={cast}
      />
      <Relay
        song={q.song}
        singers={q.singers}
        relay={q.relay ?? null}
        disabled={!!edit}
        onchange={(relay) => {
          rememberCast(q.singers, relay);
          room.send({ type: 'set_relay', item_id: q.id, relay });
        }}
      />
      <SharedMic
        singers={q.singers}
        relay={!!q.relay}
        disabled={!!edit}
        onchange={(singers) => set({ singers })}
      />{/if}
    <Record item={q} />
    <ReactionToggle item={q} />
  </section>
  <section class="tune">
    <div>
      <b>{t('common.key')}</b><Stepper
        value={q.key}
        min={-12}
        max={12}
        label={t('common.key')}
        format={keyText}
        onchange={(key) => set({ key })}
      />
    </div>
    <div>
      <b>{t('common.rate')}</b><Stepper
        value={q.rate}
        min={0.5}
        max={1.5}
        step={0.05}
        label={t('common.rate')}
        format={(v) => `${Math.round(v * 100)}%`}
        onchange={(rate) => set({ rate })}
      />
    </div>
    <Toggle
      checked={q.scoring && score}
      disabled={!score || !!edit}
      label={t('queue.scoring')}
      hint={score
        ? t('queue.scoring_hint')
        : off
          ? t('queue.scoring_off')
          : q.song.mode === 'simple'
            ? t('queue.simple')
            : t('queue.no_melody')}
      onchange={(scoring) => set({ scoring })}
    />
  </section>
</fieldset>
<AddToPlaylist bind:open={adding} songs={[q.song]} key={q.key || null} />

<style>
  .top {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-left: -10px;
  }
  h3 {
    font-size: var(--t);
    font-weight: 700;
  }
  .song {
    display: flex;
    align-items: center;
    gap: 16px;
    margin: 10px 0 18px;
  }
  .song b {
    display: block;
    font-size: var(--t-lg);
    line-height: 1.3;
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  small {
    display: block;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .keep {
    margin-top: 12px;
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .why {
    margin-top: 12px;
    font-size: var(--t-sm);
    color: var(--warn);
  }
  fieldset {
    border: 0;
    margin: 0;
    padding: 0;
  }
  fieldset:disabled {
    opacity: 0.5;
  }
  section {
    margin-top: 24px;
    padding-top: 18px;
    border-top: 1px solid var(--line);
  }
  section p {
    font-size: var(--t-sm);
  }
  .tune > div {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 0;
  }
</style>
