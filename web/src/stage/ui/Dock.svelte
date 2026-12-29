<script lang="ts">
  import {
    ChevronLeft,
    ChevronRight,
    Gauge,
    ListMusic,
    LogOut,
    Maximize,
    Mic,
    MicVocal,
    Minimize,
    Minus,
    Pause,
    Play,
    Plus,
    Repeat,
    RotateCcw,
    SkipForward,
    SlidersHorizontal,
    Sun,
    TextSearch,
    UsersRound,
    X,
  } from '@lucide/svelte';
  import type { VideoSubtitles } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { isOnline } from '@/lib/rtc';
  import CallStrip from '@/lib/rtc/CallStrip.svelte';
  import { room } from '@/lib/state/room.svelte';
  import { trial } from '@/lib/state/trial';
  import Button from '@/lib/ui/Button.svelte';
  import { keyText } from '@/lib/ui/format';
  import { rise } from '@/lib/ui/motion';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import type { Stage } from '../stage.svelte';
  import Elsewhere from './Elsewhere.svelte';
  import KeyPanel from './KeyPanel.svelte';
  import LookPanel from './LookPanel.svelte';
  import MixPanel from './MixPanel.svelte';
  import Seek from './Seek.svelte';
  export type Panel = 'key' | 'mix' | 'look' | null;
  let {
    stage,
    panel = $bindable(null),
    full,
    loopFrom,
    told = false,
    onsongs,
    onwords,
    onsubs = null,
    onfull,
    onleave,
    onmic,
    onsingers = null,
    onlead,
    onarrange,
    onloop,
    onclear,
    onpractice,
  }: {
    onsongs: (() => void) | null;
    /** Choose different lyrics */
    onwords?: () => void;
    /** Explain that the sound is on the host */
    told?: boolean;
    onsingers?: (() => void) | null;
    /**
     * The first time the song's own video is played, ask whether it has subtitles; null means no
     * need to ask
     */
    onsubs?: ((v: VideoSubtitles) => void) | null;
    onlead: () => void;
    stage: Stage;
    panel?: Panel;
    full: boolean;
    loopFrom: number | null;
    onfull: () => void;
    onleave: () => void;
    onmic: () => void;
    onarrange: () => void;
    onloop: () => void;
    onclear: () => void;
    onpractice: () => void;
  } = $props();
  const can = $derived(stage.adjust),
    tune = $derived(stage.tunable && !stage.watching),
    tr = $derived(room.transport),
    cur = $derived(room.current),
    pr = $derived(stage.practice),
    lines = $derived(stage.prep?.lines ?? []),
    hasLead = $derived(!!(cur?.song.stems.lead || cur?.song.stems.vocals)),
    lead = $derived((tr?.mix.lead ?? 0) > 0.02),
    toggleKey = () => (panel = panel === 'key' ? null : 'key'),
    key = (d: number) =>
      tr && room.send({ type: 'set_key', key: Math.max(-12, Math.min(12, tr.key + d)) }),
    rate = (d: number) =>
      tr &&
      room.send({
        type: 'set_rate',
        rate: Math.round(Math.max(0.5, Math.min(1.5, tr.rate + d * 0.05)) * 100) / 100,
      });
</script>

{#if tr && cur}
  {#if panel}<div
      class={['pop glass', panel]}
      transition:rise|global
      role="group"
      aria-label={t(`stage.dock.${panel}`)}
    >
      <header>
        <h2>{t(`stage.dock.${panel}`)}</h2>
        <IconButton label={t('common.close')} onclick={() => (panel = null)}><X /></IconButton>
      </header>
      <div class="in">
        {#if panel === 'mix'}<MixPanel
            loops={!stage.together || stage.disrupt}
            can={stage.tunable}
            simple={stage.simple}
            {onmic}
            from={loopFrom}
            ona={onloop}
            onb={onloop}
            {onclear}
          />{:else if panel === 'key'}<KeyPanel can={tune} rated={can} />{:else}<LookPanel
            {stage}
            {onarrange}
          />{/if}
      </div>
    </div>{/if}
  <div
    class="dock glass"
    data-skin="dock"
    transition:rise|global
    role="group"
    aria-label={t('stage.dock.label')}
  >
    {#if isOnline(room.room)}<div class="row call"><CallStrip size={36} /></div>{/if}
    {#if told}<div class="row"><Elsewhere /></div>{/if}
    {#if onsubs}<div class="row practice">
        <span>{t('stage.subs.ask')}</span><i class="sp"></i><Button onclick={() => onsubs('dim')}>
          {t('stage.subs.dim')}
        </Button><Button onclick={() => onsubs('raise')}>{t('stage.subs.raise')}</Button><Button
          variant="ghost"
          onclick={() => onsubs('keep')}
        >
          {t('stage.subs.no')}
        </Button>
      </div>{/if}
    {#if pr}<div class="row practice">
        <IconButton
          label={t('stage.practice.prev')}
          disabled={pr.line <= 0}
          onclick={() => stage.practise(pr.line - 1)}
        >
          <ChevronLeft />
        </IconButton><span class="num">
          {t('stage.practice.line', { n: pr.line + 1, total: lines.length })}
        </span><IconButton
          label={t('stage.practice.next')}
          disabled={pr.line >= lines.length - 1}
          onclick={() => stage.practise(pr.line + 1)}
        >
          <ChevronRight />
        </IconButton><span class="tg">
          <Toggle
            label={t('stage.practice.guided')}
            checked={pr.guided}
            onchange={(on) => stage.setGuided(on)}
          />
        </span><i class="sp"></i><Button onclick={() => stage.stopPractice()}>
          {t('stage.practice.stop')}
        </Button>
      </div>{/if}
    <Seek
      pos={stage.pos}
      duration={cur.song.duration_ms}
      sections={cur.song.sections}
      loop={tr.loop_ms ?? null}
      from={loopFrom}
      disabled={!stage.disrupt}
      onseek={(ms) => stage.seek(ms)}
    />
    <div class="row main">
      <span data-primary>
        <IconButton
          solid
          disabled={!can}
          label={tr.playing ? t('common.pause') : t('common.play')}
          onclick={() => room.send({ type: tr.playing ? 'pause' : 'play' })}
        >
          {#if tr.playing}<Pause fill="currentColor" />{:else}<Play fill="currentColor" />{/if}
        </IconButton>
      </span>
      <span class="o2">
        <IconButton
          disabled={!stage.disrupt}
          label={t('common.restart')}
          onclick={() => room.send({ type: 'restart' })}
        >
          <RotateCcw />
        </IconButton>
      </span>{#if !trial}<span class="o4">
          <IconButton
            disabled={!stage.disrupt}
            label={t('common.skip')}
            onclick={() => room.send({ type: 'skip' })}
          >
            <SkipForward />
          </IconButton>
        </span>{/if}<i class="br"></i>
      <span class="step" role="group" aria-label={t('common.key')}>
        <IconButton
          label={t('stage.dock.key_down')}
          disabled={!tune || tr.key <= -12}
          onclick={() => key(-1)}
        >
          <Minus size={20} />
        </IconButton><button
          type="button"
          class="val num"
          aria-expanded={panel === 'key'}
          aria-label="{t('stage.dock.key')}{t('common.sep.colon')}{keyText(tr.key)}"
          onclick={toggleKey}
        >
          <span class="w">
            {keyText(tr.key)}{#each [0, -12] as k (k)}<i aria-hidden="true">{keyText(k)}</i>{/each}
          </span>
        </button><IconButton
          label={t('stage.dock.key_up')}
          disabled={!tune || tr.key >= 12}
          onclick={() => key(1)}
        >
          <Plus size={20} />
        </IconButton>
      </span>
      <span class="step" role="group" aria-label={t('common.rate')}>
        <IconButton
          label={t('stage.dock.slower')}
          disabled={!can || tr.rate <= 0.5}
          onclick={() => rate(-1)}
        >
          <Minus size={20} />
        </IconButton><button
          type="button"
          class="val num"
          aria-expanded={panel === 'key'}
          aria-label="{t('stage.dock.key')}{t('common.sep.colon')}{Math.round(tr.rate * 100)}%"
          onclick={toggleKey}
        >
          <Gauge size={16} aria-hidden="true" />{Math.round(tr.rate * 100)}%
        </button><IconButton
          label={t('stage.dock.faster')}
          disabled={!can || tr.rate >= 1.5}
          onclick={() => rate(1)}
        >
          <Plus size={20} />
        </IconButton>
      </span>
      <i class="sp"></i>
      {#if hasLead}<IconButton
          label={t(lead ? 'stage.dock.lead_off' : 'stage.dock.lead_on')}
          pressed={lead}
          disabled={!stage.tunable}
          onclick={onlead}
        >
          <MicVocal />
        </IconButton>{/if}
      {#if lines.length && !pr && !stage.simple}<IconButton
          disabled={!stage.disrupt}
          label={t('stage.dock.practice')}
          onclick={onpractice}
        >
          <Repeat />
        </IconButton>{/if}
      <IconButton
        label={t('stage.dock.mix')}
        pressed={panel === 'mix'}
        aria-expanded={panel === 'mix'}
        onclick={() => (panel = panel === 'mix' ? null : 'mix')}
      >
        <SlidersHorizontal />
      </IconButton>
      <IconButton
        label={t('stage.dock.look')}
        pressed={panel === 'look'}
        aria-expanded={panel === 'look'}
        onclick={() => (panel = panel === 'look' ? null : 'look')}
      >
        <Sun />
      </IconButton>
      {#if onwords}<span class="words">
          <IconButton label={t('order.lyrics.title')} onclick={onwords}><TextSearch /></IconButton>
        </span>{/if}
      {#if onsingers}<IconButton label={t('remote.singers')} onclick={onsingers}>
          <UsersRound />
        </IconButton>{/if}
      <IconButton label={t('stage.dock.mic')} onclick={onmic}>
        <Mic />
      </IconButton>{#if onsongs}<IconButton label={t('stage.idle.choose')} onclick={onsongs}>
          <ListMusic />
        </IconButton>{/if}
      <span class="o5">
        <IconButton
          label={full ? t('stage.dock.full_exit') : t('stage.dock.full')}
          onclick={onfull}
        >
          {#if full}<Minimize />{:else}<Maximize />{/if}
        </IconButton>
      </span><span class="o1">
        <IconButton label={t('stage.leave')} onclick={onleave}><LogOut /></IconButton>
      </span>
    </div>
  </div>
{/if}

<style>
  .dock {
    position: absolute;
    z-index: 6;
    left: 50%;
    translate: -50%;
    bottom: max(16px, 1.8vh);
    width: min(calc(1240px * var(--scale)), calc(100vw - 32px));
    padding: 10px calc(18px * var(--scale)) 12px;
    border-radius: var(--radius-lg);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .main {
    margin-top: 2px;
  }
  .sp {
    flex: 1;
  }
  .br {
    display: none;
  }
  [data-primary] {
    margin-right: 4px;
  }
  .step {
    display: inline-flex;
    align-items: center;
    border-radius: 99px;
    background: var(--fill);
    margin-left: 6px;
  }
  .val {
    min-width: calc(62px * var(--scale));
    min-height: var(--ctl);
    border-radius: 12px;
    text-align: center;
    font-weight: 700;
    white-space: nowrap;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
  }
  /* Room for the widest key, so + and − do not move while the key changes. */
  .w {
    display: grid;
    justify-items: center;
  }
  .w > i {
    visibility: hidden;
    height: 0;
    font-style: normal;
  }
  .call {
    padding: 2px 0 8px;
  }
  .call:empty {
    display: none;
  }
  .practice {
    padding: 0 0 6px;
    margin-bottom: 4px;
    border-bottom: 1px solid var(--line);
    font-weight: 700;
    flex-wrap: wrap;
  }
  .tg {
    margin-left: 18px;
  }
  .pop {
    position: absolute;
    z-index: 7;
    right: max(16px, calc(50vw - 620px * var(--scale)));
    bottom: calc(max(16px, 1.8vh) + 128px * var(--scale));
    width: calc(440px * var(--scale));
    max-height: calc(100% - 180px * var(--scale));
    display: flex;
    flex-direction: column;
    border-radius: var(--radius-lg);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 10px 10px 4px 22px;
  }
  .in {
    overflow: auto;
    padding: 4px 22px 20px;
    overscroll-behavior: contain;
  }
  @media (max-width: 599px) {
    .words {
      display: none;
    }
  }
  @media (max-width: 1239px) {
    .dock {
      width: calc(100vw - 24px);
    }
  }
  @media (max-width: 899px) {
    .sp {
      display: none;
    }
    .main {
      flex-wrap: wrap;
      justify-content: center;
      gap: 4px 2px;
    }
    .step {
      margin: 0 2px;
    }
    .val {
      min-width: 52px;
    }
    .pop {
      right: 12px;
      left: 12px;
      width: auto;
      bottom: 12px;
      max-height: 72%;
      z-index: 8;
    }
  }
  /* Portrait phones always use three rows: playback, key and speed, tools. */
  @media (max-width: 599px) and (orientation: portrait) {
    .main {
      justify-content: space-between;
      gap: 6px 2px;
    }
    .main > :global(*) {
      order: 9;
    }
    .br,
    .sp {
      display: block;
      flex: 0 0 100%;
      height: 0;
    }
    .main > .br {
      order: 6;
    }
    .main > .step {
      order: 7;
      /* Room for the longest key name between − and +. */
      flex: 1 1 auto;
      margin: 0;
      justify-content: space-between;
    }
    .step .val {
      min-width: max-content;
    }
    .step .val > :global(svg) {
      display: none;
    }
    .main > .step + .step {
      margin-left: 8px;
    }
    .main > .sp {
      order: 8;
    }
    .main > .o1 {
      order: 1;
    }
    .main > .o2 {
      order: 2;
    }
    .main > [data-primary] {
      order: 3;
      margin: 0;
    }
    .main > .o4 {
      order: 4;
    }
    .main > .o5 {
      order: 5;
    }
  }
  @media (max-width: 899px) and (max-height: 500px) {
    .pop {
      max-height: calc(100% - 24px);
      left: auto;
      width: 420px;
    }
  }
  @media (max-height: 500px) {
    .dock {
      bottom: 8px;
      padding: 4px 12px 6px;
    }
    .main {
      flex-wrap: nowrap;
      overflow-x: auto;
      justify-content: flex-start;
    }
  }
  [data-primary] :global(button:disabled) {
    background: color-mix(in srgb, #fff 38%, transparent);
    color: #000;
    opacity: 1;
  }
</style>
