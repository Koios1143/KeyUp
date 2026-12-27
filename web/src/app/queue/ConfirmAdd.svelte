<script lang="ts">
  import type { Relay as Division, SingerSlot } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { isTogether } from '@/lib/rtc/delays';
  import { mine as own } from '@/lib/songs/best.svelte';
  import LastKey from '@/lib/songs/LastKey.svelte';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Cover from '@/lib/ui/Cover.svelte';
  import { keyText } from '@/lib/ui/format';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { askAdd } from './ask.svelte';
  import { guests } from './guests.svelte';
  import { lastCast, rememberCast } from './last';
  import { maxSingers, peopleOf, toggleSinger } from './queue';
  import Relay from './Relay.svelte';
  import Who from './Who.svelte';

  /**
   * Confirmation is not accepted right after it appears: a double tap or a held Enter will not go
   * straight through.
   */
  const SETTLE = 300;
  let open = $state(false),
    always = $state(false),
    shown = $state.raw(askAdd.now),
    since = 0,
    foot = $state<HTMLElement>(),
    singers = $state.raw<SingerSlot[]>([]),
    relay = $state.raw<Division | null>(null),
    last = $state.raw(lastCast()),
    key = $state(0);
  const lastKey = $derived(shown ? own.key.get(shown.song.id) : undefined);
  const mine = $derived(session.me?.profile),
    people = $derived(peopleOf(room.room, [], guests.allowed ? guests.list : [])),
    viewer = $derived(room.room?.members.find((m) => m.id === room.memberId)?.kind === 'viewer');
  $effect(() => {
    const a = askAdd.now;
    if (a) {
      own.want();
      shown = a;
      key = a.key ?? 0;
      always = false;
      open = true;
      since = performance.now();
      last = lastCast();
      relay = null;
      const p = session.me?.profile;
      singers = p
        ? [
            {
              part: 'a',
              profile: $state.snapshot(p) as typeof p,
              mic_id: null,
              member_id: room.memberId ?? null,
            },
          ]
        : [];
    } else open = false;
  });
  $effect(() => {
    if (!open && askAdd.now) askAdd.no();
  });
  $effect(() => {
    if (open) foot?.querySelector<HTMLElement>('.go button')?.focus();
  });
  /**
   * No need to ask when you are alone in the room and cannot add guests, or when singing together
   * online, where everyone sings.
   */
  const asks = $derived(
      !isTogether(room.room) &&
        !!mine &&
        !viewer &&
        !!room.room &&
        (people.length > 1 || guests.allowed),
    ),
    recorded = $derived(session.info?.features.recording !== false);
  /** People who sang together last time and are present now. */
  const same = $derived.by(() => {
    const l = last.people.flatMap((id) => people.filter((x) => x.p.id === id));
    return l.length > 1 && l.length === last.people.length ? l : null;
  });
  function change(next: SingerSlot[]) {
    const more = next.length > singers.length;
    singers = next;
    if (next.length < 2) relay = null;
    else if (more && next.length === 2 && (last.order || room.room?.mode === 'split'))
      relay = { order: last.order ?? 'line', plan: '' };
    else if (relay && relay.order !== 'custom') relay = { ...relay, plan: '' };
  }
  function again() {
    let l: SingerSlot[] = [];
    for (const x of same ?? []) l = toggleSinger(l, x.p, x.member, 8) ?? l;
    relay = last.order ? { order: last.order, plan: '' } : null;
    singers = l;
  }
  const yes = () => {
    if (performance.now() - since <= SETTLE) return;
    const chose =
      asks && (singers.length > 1 || (singers.length === 1 && singers[0].profile?.id !== mine?.id));
    if (chose) rememberCast(singers, relay);
    const tuned = key !== (shown?.key ?? 0);
    askAdd.yes(
      always,
      chose || tuned ? { ...(chose && { singers, relay }), ...(tuned && { key }) } : undefined,
    );
  };
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  onkeydowncapture={(e) => {
    if (e.repeat && e.key === 'Enter') e.preventDefault();
  }}
>
  <Sheet bind:open title={t(shown?.next ? 'queue.ask.next' : 'queue.ask.add')} center>
    {#if shown}
      <div class="song">
        {#if 'cover' in shown.song}<Cover song={shown.song as never} size={72} />{/if}<span>
          <b>{shown.song.title}</b>{#if shown.song.artist}<small>
              {shown.song.artist}
            </small>{/if}{#if key}<small>{t('queue.key_tag', { k: keyText(key) })}</small>{/if}
        </span>
      </div>
      {#if lastKey !== undefined}<div class="key">
          <LastKey last={lastKey} bind:key max={12} />
        </div>{/if}
      {#if mine && !viewer && room.room}
        <section hidden={!asks}>
          <h3>{t('queue.cast.title')}</h3>
          <Who
            {singers}
            max={maxSingers(!!relay || singers.length === 0)}
            keep={!!relay}
            onchange={change}
          />
          {#if same && singers.length === 1}<div class="same">
              <Button variant="ghost" onclick={again}>
                {t('queue.cast.same', {
                  names: same.map((x) => x.p.name).join(t('common.sep.and')),
                })}
              </Button>
            </div>{/if}
          <Relay
            song={shown.song}
            {singers}
            {relay}
            note={recorded ? t('queue.cast.will_record') : undefined}
            onchange={(r) => (relay = r)}
          />
        </section>
      {/if}
      <label><input type="checkbox" bind:checked={always} />{t('queue.ask.always')}</label>
    {/if}
    {#snippet footer()}<div class="foot" bind:this={foot}>
        <Button onclick={() => (open = false)}>{t('common.cancel')}</Button><span class="go">
          <Button variant="primary" onclick={yes}>
            {t(shown?.next ? 'songs.add_next' : 'songs.add')}
          </Button>
        </span>
      </div>{/snippet}
  </Sheet>
</div>

<style>
  .song {
    display: flex;
    align-items: center;
    gap: 16px;
  }
  .song span {
    min-width: 0;
  }
  b {
    display: block;
    font-size: var(--t-lg);
    overflow-wrap: anywhere;
  }
  small {
    display: block;
    color: var(--ink-2);
    font-size: var(--t-sm);
    margin-top: 2px;
  }
  .key {
    margin-top: 16px;
  }
  section {
    margin-top: 22px;
  }
  h3 {
    font-size: var(--t);
    font-weight: 700;
  }
  .same {
    margin: 6px 0 0 -12px;
  }
  label {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 44px;
    margin-top: 14px;
    color: var(--ink-2);
    font-size: var(--t-sm);
    cursor: pointer;
  }
  input {
    width: 18px;
    height: 18px;
    accent-color: var(--a);
  }
  .foot {
    display: flex;
    gap: 10px;
    justify-content: flex-end;
    width: 100%;
  }
  @media (max-width: 759px) {
    .foot > :global(*) {
      flex: 1;
    }
    .go :global(button) {
      width: 100%;
    }
  }
</style>
