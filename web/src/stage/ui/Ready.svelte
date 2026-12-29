<script lang="ts">
  import {
    ArrowLeftRight,
    LogOut,
    Mic,
    Play,
    Settings2,
    SkipForward,
    UsersRound,
  } from '@lucide/svelte';
  import { untrack } from 'svelte';
  import { MediaQuery } from 'svelte/reactivity';
  import { api, upkeep, type VocalRange } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { suggestKey } from '@/lib/state/keyfit';
  import { micOf } from '@/lib/state/mic-of';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { sound } from '@/lib/state/sound.svelte';
  import { trial } from '@/lib/state/trial';
  import Button from '@/lib/ui/Button.svelte';
  import { keyText } from '@/lib/ui/format';
  import { queue } from '@/app/queue/state.svelte';
  import RecordSwitch from '@/app/queue/Record.svelte';
  import SharedMic from '@/app/queue/SharedMic.svelte';
  import type { QueueItem } from '@/lib/api/types';
  import Cover from '@/lib/ui/Cover.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import ProfileCard from '@/lib/ui/ProfileCard.svelte';
  import Stepper from '@/lib/ui/Stepper.svelte';
  import type { Stage } from '../stage.svelte';
  import Meter from './Meter.svelte';
  import PhoneLink from './PhoneLink.svelte';
  let {
    stage,
    onmic,
    onsingers,
    onleave,
  }: { stage: Stage; onmic: () => void; onsingers: () => void; onleave: () => void } = $props();
  /**
   * The server starts automatically after counting down unless someone presses pause. The seconds
   * are a party rule setting; 0 means no countdown.
   */
  const readyMs = $derived((room.room?.party?.start_countdown_s ?? 4) * 1000),
    narrow = new MediaQuery('(max-width: 759px)'),
    low = new MediaQuery('(max-height: 500px)');
  let now = $state(performance.now()),
    range = $state.raw<VocalRange | null>(null);
  $effect(() => {
    const id = setInterval(() => (now = performance.now()), 200);
    return () => clearInterval(id);
  });
  const item = $derived(room.current),
    song = $derived(item?.song),
    left = $derived(Math.ceil((readyMs - (now - stage.readyAt)) / 1000)),
    counting = $derived(!stage.held && left > 0 && now - stage.readyAt < readyMs),
    solo = $derived(stage.singers.length === 1 ? stage.singers[0].profile?.id : undefined),
    tr = $derived(room.transport);
  /** One sound per second for the last three seconds. */
  const beep = $derived(counting && left <= 3 ? left : 0);
  $effect(() => {
    if (beep && stage.role !== 'mirror') untrack(() => sound.play('countdown'));
  });
  $effect(() => {
    const id = solo;
    range = null;
    if (id)
      api
        .stats(id)
        .then((s) => {
          if (solo === id) range = s?.range ?? null;
        })
        .catch(() => {});
  });
  const tip = $derived(tr?.key === 0 ? suggestKey(song?.range, range) : null),
    micOff = $derived(stage.micAllowed && stage.role !== 'mirror' && stage.role !== 'native'),
    denied = $derived(stage.st.mics.some((m) => m.status === 'denied')),
    note = $derived(
      stage.st.status === 'ready'
        ? stage.noChart
          ? 'no_lyrics'
          : stage.simple
            ? 'simple'
            : !stage.scored
              ? 'unscored'
              : !stage.prep?.notes.length && !stage.prep?.said.length
                ? 'no_melody'
                : stage.engine?.kind === 'browser' && !stage.st.scoring
                  ? 'no_score'
                  : stage.joined
                    ? 'shared'
                    : null
        : null,
    );
  // The cover and title from the song page move to here. Notify as soon as it is placed, without
  // waiting for the image to download.
  $effect(() => {
    const id = song?.id;
    if (id) dispatchEvent(new CustomEvent('kara:ready-shown', { detail: { song_id: id } }));
  });
  const change = (x: Partial<Pick<QueueItem, 'scoring' | 'singers'>>) => {
    if (item)
      room.send({
        type: 'update_item',
        item_id: item.id,
        key: null,
        rate: null,
        scoring: x.scoring ?? null,
        singers: x.singers ?? null,
      });
  };
  const fixed = $derived(!item || !!queue.can.edit(item)),
    scorable = $derived(
      !stage.simple && !stage.noChart && session.info?.features.scoring !== false,
    );
  /**
   * With three or more people and no microphone open yet: one press opens them all, so there is no
   * need for a button under each person.
   */
  const onceForAll = $derived(
    micOff &&
      stage.singers.length > 2 &&
      !stage.st.mics.some((m) => m.status === 'on') &&
      stage.singers.some((s) => s.source === 'none'),
  );
  /** The browser's permission prompt must be answered first, so the countdown stops and waits. */
  const allow = () => {
    if (counting && stage.adjust) hold();
    if (denied) onmic();
    else void stage.unlock();
  };
  /**
   * Which microphone this person uses: number and device name. A glance before singing allows
   * swapping if the wrong one was picked up.
   */
  function micFor(s: Stage['singers'][number]) {
    if (stage.role === 'native') {
      const m = micOf(
        room.room,
        item?.singers.find((x) => x.profile?.id === s.profile?.id && x.part === s.part) ??
          item?.singers.find((x) => x.profile?.id === s.profile?.id),
      );
      return m && { n: m.n, label: m.n ? m.label : '', db: heard[m.id] };
    }
    if (s.source !== 'local' || s.mic === undefined) return null;
    const m = stage.st.mics[s.mic];
    return {
      n: s.mic < 8 ? s.mic + 1 : null,
      label: s.mic < 8 ? (m?.label ?? '') : '',
      db: stage.levels[s.mic]?.db,
    };
  }
  // When the host plays, the volume is on the server and there is no pitch data before singing
  // starts, so query the current input level directly.
  let heard = $state.raw<Record<string, number>>({});
  $effect(() => {
    if (stage.role !== 'native' || !room.room?.mics.length) return;
    let on = true,
      id: ReturnType<typeof setTimeout>;
    const ask = async () => {
      const a = await upkeep.audioStatus().catch(() => null);
      if (!on) return;
      if (a) heard = Object.fromEntries((a.levels ?? []).map((l) => [l.mic_id, l.rms_db]));
      id = setTimeout(ask, a ? 150 : 2000);
    };
    void ask();
    return () => {
      on = false;
      clearTimeout(id);
    };
  });
  const go = () => {
      void stage.unlock();
      room.send({ type: 'play' });
    },
    hold = () => {
      stage.held = true;
      room.send({ type: 'pause' });
    };
</script>

{#if item && song}
  <div data-skin="ready" class={['ready', { crowd: stage.singers.length > 2 || !!item.relay }]}>
    <header>
      <span class="cov"><Cover {song} /></span>
      <div>
        <h1>{song.title}</h1>
        <p class="cut">
          {song.artist}{#if item.relay}<b>
              {t('queue.cast.relay')}{t('common.sep.comma')}{t(
                `queue.cast.orders.${item.relay.order}`,
              )}
            </b>{/if}
        </p>
      </div>
    </header>
    <ul
      class={{
        many: stage.singers.length > 2,
        row: stage.singers.length === 3 || stage.singers.length === 4,
        mob: stage.singers.length > 4,
        duo: stage.singers.length === 2,
      }}
    >
      {#each stage.singers as s (s.part)}{const m = $derived(micFor(s))}
        <li>
          {#if s.profile}<ProfileCard
              profile={s.profile}
              layout={stage.singers.length > 4 || (narrow.current && stage.singers.length > 2)
                ? 'compact'
                : 'banner'}
              size={low.current || (narrow.current && stage.singers.length > 2)
                ? 'sm'
                : narrow.current
                  ? 'md'
                  : stage.singers.length > 2
                    ? 'lg'
                    : 'stage'}
            />{:else}<b class="anon">{stage.name(s)}</b>{/if}
          {#if stage.joined && s !== stage.singers[0]}{:else if m}<div class="lv">
              <Mic size={20} aria-hidden="true" /><span class="which">
                <b>
                  {m.n ? t('stage.mic.singer_n', { n: m.n }) : t('stage.ready.mic_phone')}
                </b>{#if m.label}<small class="cut">{m.label}</small>{/if}
              </span><Meter db={m.db} color="var(--{s.part})" label={t('common.mic')} />
            </div>
          {:else if s.source === 'none' && micOff && !onceForAll}<div class="lv">
              {#if stage.st.mics.some((m) => m.status === 'on')}<span class="dim">
                  {t('stage.ready.mic_none')}
                </span>{:else}<Button onclick={allow}>
                  <Mic size={20} />{denied ? t('stage.ready.mic_denied') : t('stage.ready.mic_on')}
                </Button>{/if}
            </div>{/if}
        </li>
      {/each}
    </ul>
    {#if onceForAll}<div class="once">
        <Button onclick={allow}>
          <Mic size={20} />{denied ? t('stage.ready.mic_denied') : t('stage.ready.mic_on')}
        </Button>
      </div>{/if}
    <footer>
      <fieldset class="tune" disabled={!stage.adjust}>
        <div class="kv">
          <span>{t('common.key')}</span><Stepper
            label={t('common.key')}
            value={tr?.key ?? 0}
            min={-12}
            max={12}
            format={keyText}
            onchange={(key) => room.send({ type: 'set_key', key })}
          />
        </div>
        {#if tip && stage.adjust}<Button
            variant="ghost"
            onclick={() => room.send({ type: 'set_key', key: tip })}
          >
            {t('stage.ready.suggest', { key: keyText(tip) })}
          </Button>{/if}
        <div class="kv">
          <span>{t('common.rate')}</span><Stepper
            label={t('common.rate')}
            value={Math.round((tr?.rate ?? 1) * 100)}
            min={50}
            max={150}
            step={5}
            format={(v) => `${v}%`}
            onchange={(v) => room.send({ type: 'set_rate', rate: v / 100 })}
          />
        </div>
      </fieldset>
      {#if scorable || (stage.role !== 'mirror' && item.singers.length > 1)}<div class="sw">
          {#if scorable}<Toggle
              label={t('stage.ready.scoring')}
              checked={item.scoring}
              disabled={fixed}
              onchange={(scoring) => change({ scoring })}
            />{/if}{#if stage.role === 'host' && room.room?.mode === 'local' && item.singers.length > 1 && !room.room.shared_mic && !room.room.mics.some((m) => m.enabled)}<Toggle
              label={t('queue.share_mic')}
              checked={stage.shared}
              onchange={(on) => (stage.sharedFor = on ? item.id : null)}
            />{:else}<SharedMic
              singers={item.singers}
              relay={!!item.relay}
              disabled={fixed}
              onchange={(singers) => change({ singers })}
            />{/if}
        </div>{/if}
      {#if stage.role !== 'mirror' && !trial}<div class="rec"><RecordSwitch {item} /></div>{/if}
      {#if stage.recastable && !fixed && !trial}<div class="sw">
          <Button
            onclick={() => {
              if (counting && stage.adjust) hold();
              onsingers();
            }}
          >
            <UsersRound size={20} />{t('stage.ready.recast')}
          </Button>{#if stage.swap}<Button
              onclick={() => {
                if (counting && stage.adjust) hold();
                stage.swap?.();
              }}
            >
              <ArrowLeftRight size={20} />{t('remote.swap_mics')}
            </Button>{/if}
        </div>{/if}
      <div class="go">
        <span data-primary>
          <Button variant="primary" disabled={!stage.adjust} onclick={go}>
            <Play size={20} fill="currentColor" />{t('stage.ready.start')}
          </Button>
        </span>{#if counting && stage.adjust}<Button onclick={hold}>
            {t('stage.ready.wait')}
          </Button>{/if}<span class="icons">
          {#if !trial}<IconButton
              label={t('common.skip')}
              onclick={() => room.send({ type: 'skip' })}
            >
              <SkipForward />
            </IconButton>{/if}{#if stage.role === 'host'}<PhoneLink
              onopen={() => {
                if (counting && stage.adjust) hold();
              }}
            />{/if}<IconButton label={t('stage.dock.mic')} onclick={onmic}>
            <Settings2 />
          </IconButton>
        </span>
      </div>
      <p class={['num', denied ? 'warn' : 'dim']} role="status">
        {#if denied}{t(
            'stage.ready.mic_blocked',
          )}{:else if stage.st.status === 'loading' && stage.st.loaded < 1}{t(
            'stage.ready.loading',
            { n: Math.round(stage.st.loaded * 100) },
          )}{:else if counting}{t('stage.ready.starting', { n: left })}{:else if note}{t(
            `stage.ready.${note}`,
          )}{:else}{t('stage.ready.waiting')}{/if}{#if counting && note && !denied}{t(
            'common.sep.stop',
          )}{t(`stage.ready.${note}`)}{/if}
      </p>
    </footer>
    <span class="out">
      <Button variant="ghost" onclick={onleave}><LogOut size={20} />{t('stage.leave')}</Button>
    </span>
  </div>
{/if}

<style>
  /*
   * The cover and title arrive first, then the singer cards and controls come in from the right in
   * turn.
   */
  .ready > ul > li {
    animation: ready-in 0.6s 0.22s var(--ease) both;
  }
  .ready > ul > li:nth-child(2) {
    animation-delay: 0.29s;
  }
  .ready > ul > li:nth-child(n + 3) {
    animation-delay: 0.36s;
  }
  .ready > footer {
    animation: ready-in 0.6s 0.4s var(--ease) both;
  }
  .out {
    animation: ready-fade 0.4s 0.5s both;
  }
  @keyframes ready-in {
    from {
      opacity: 0;
      translate: 90px 0;
    }
  }
  @keyframes ready-fade {
    from {
      opacity: 0;
    }
  }
  :global(.calm-motion) .ready :is(li, footer) {
    animation-name: ready-fade;
  }
  .ready {
    position: absolute;
    inset: 0;
    overflow: auto;
    display: grid;
    align-content: safe center;
    gap: clamp(20px, 4.4vh, 72px);
    padding: clamp(20px, 4vh, 90px) clamp(20px, 6vw, 220px);
  }
  h1 {
    font-size: clamp(34px, 5.6vw, 170px);
    line-height: 1.1;
    padding-bottom: 0.12em;
    margin-bottom: -0.12em;
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .crowd {
    gap: clamp(14px, 2.8vh, 56px);
  }
  .crowd h1 {
    font-size: clamp(30px, 3.6vw, 110px);
    padding-right: 140px;
  }
  header {
    display: flex;
    align-items: center;
    gap: clamp(16px, 2.6vw, 64px);
    min-width: 0;
  }
  header > div {
    min-width: 0;
  }
  .cov {
    width: clamp(72px, min(20vh, 24vw), 420px);
    flex: none;
    view-transition-name: song-cover;
  }
  h1 {
    view-transition-name: song-title;
  }
  .crowd .cov {
    width: clamp(64px, 12vh, 260px);
  }
  header p {
    font-size: clamp(18px, 1.9vw, 52px);
    color: var(--ink-2);
    margin-top: 0.3em;
  }
  .sw {
    display: flex;
    flex-wrap: wrap;
    gap: 0 32px;
  }
  .warn {
    color: var(--warn);
    font-weight: 700;
  }
  ul {
    display: flex;
    flex-wrap: wrap;
    gap: clamp(14px, 2vw, 40px);
  }
  li {
    display: grid;
    grid-template-columns: minmax(0, 100%);
    gap: 12px;
    justify-items: stretch;
    max-width: 100%;
  }
  .many {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, max-content));
  }
  .many > li > :global(.card) {
    max-width: 100%;
  }
  .duo {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, max-content));
  }
  .duo > li {
    min-width: 0;
  }
  .duo > li > :global(.card) {
    max-width: 100%;
  }
  .lv {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: var(--ctl);
  }
  .lv > :global(svg) {
    flex: none;
  }
  .lv > :global([role='meter']) {
    flex: 1;
    min-width: 72px;
  }
  .which {
    min-width: 0;
    max-width: 60%;
  }
  .which b {
    display: block;
    white-space: nowrap;
    font-size: var(--t-lg);
    line-height: 1.25;
  }
  .which small {
    display: block;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .anon {
    font-size: var(--t-xl);
    font-weight: 900;
    min-width: 240px;
  }
  footer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 14px 28px;
  }
  .tune,
  .go,
  .sw {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
  }
  .tune,
  .sw {
    column-gap: 28px;
  }
  .icons {
    display: flex;
    gap: 10px;
  }
  .kv {
    display: flex;
    align-items: center;
    gap: 10px;
    font-weight: 700;
  }
  .out {
    position: absolute;
    right: 16px;
    top: 16px;
  }
  footer p {
    flex-basis: 100%;
    min-height: 1.5em;
  }
  header p b {
    margin-left: 1.4em;
    color: var(--ink);
  }
  .rec:empty {
    display: none;
  }
  /*
   * With three or four people the singer cards sit in one row, so the start button is not pushed
   * off screen; the text lower limit --floor is set in View.
   */
  @media (min-width: 900px) and (min-height: 600px) {
    .many > li > :global(.card) {
      --w: min(31vw, 46vh);
    }
    .row {
      grid-auto-flow: column;
      grid-template-columns: none;
      grid-auto-columns: minmax(0, max-content);
    }
    .row > li > :global(.card) {
      --w: min(27vw, 46vh);
    }
    .row:has(li:nth-child(4)) > li > :global(.card) {
      --w: min(20vw, 46vh);
    }
    .crowd .duo > li > :global(.card) {
      --w: min(38vw, 62vh);
    }
    .mob {
      grid-template-columns: repeat(4, minmax(0, max-content));
    }
    .mob > li > :global(.card) {
      --w: min(20vw, 46vh);
    }
  }
  @media (max-width: 759px) {
    ul,
    .many,
    .duo {
      display: grid;
      grid-template-columns: minmax(0, 1fr);
    }
    .many {
      grid-template-columns: repeat(2, minmax(0, 1fr));
      gap: 12px;
    }
    .many > li {
      gap: 6px;
    }
    .many > li > :global(.card) {
      --w: 100%;
      width: 100%;
    }
    .many .lv > :global(button) {
      padding-inline: 12px;
    }
    .many .lv > :global([role='meter']) {
      min-width: 24px;
    }
    .many .which {
      flex: none;
      max-width: 100px;
    }
    .crowd h1 {
      padding-right: 0;
    }
    header p b {
      display: block;
      margin: 0;
    }
    .rec {
      order: -2;
      width: 100%;
    }
    .go {
      order: -1;
      gap: 8px;
      width: 100%;
    }
    .go > [data-primary] {
      flex: 1 0 auto;
    }
    .go > [data-primary] > :global(button) {
      width: 100%;
    }
    .tune {
      width: 100%;
    }
    .kv {
      width: 100%;
      justify-content: space-between;
    }
    .ready {
      align-content: start;
      padding-top: 56px;
    }
  }
  @media (max-height: 500px) {
    .ready {
      gap: 12px;
      padding-block: 12px;
      align-content: start;
    }
    h1 {
      font-size: 30px;
      -webkit-line-clamp: 1;
      line-clamp: 1;
    }
    header p {
      font-size: 16px;
      margin: 0;
    }
    ul,
    .many,
    .duo {
      display: flex;
      flex-wrap: nowrap;
    }
    li {
      max-width: 300px;
      gap: 6px;
    }
    .cov {
      width: 56px;
    }
    header > div {
      display: flex;
      align-items: baseline;
      gap: 14px;
    }
    footer {
      gap: 8px 20px;
    }
    footer p {
      flex-basis: auto;
    }
    .go {
      order: -1;
    }
    header {
      padding-right: 110px;
    }
    .crowd h1 {
      padding-right: 0;
    }
    header p {
      flex: none;
    }
    .many .which {
      flex: none;
    }
    .many .lv > :global([role='meter']) {
      min-width: 24px;
    }
  }
  fieldset {
    border: 0;
    padding: 0;
    margin: 0;
    min-width: 0;
  }
</style>
