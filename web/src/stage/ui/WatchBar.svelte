<!--
  Bottom row while watching: choose whose singing to hear, backing track volume, send reactions.
-->
<script lang="ts">
  import { Ellipsis, Music2, Smile, Volume2, VolumeX } from '@lucide/svelte';
  import type { Part } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { rtc } from '@/lib/rtc';
  import { room } from '@/lib/state/room.svelte';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import { canReact } from '@/pages/remote/permissions';
  import React from '@/pages/remote/React.svelte';
  import type { Stage } from '../stage.svelte';
  let {
    stage,
    colors,
    onmore,
  }: { stage: Stage; colors: Record<Part, string>; onmore: () => void } = $props();
  let faces = $state(false);
  const singers = $derived(stage.singers.filter((s) => s.memberId)),
    ids = $derived(singers.map((s) => s.memberId!)),
    all = $derived(rtc.hearing === null),
    on = (id: string) => rtc.hearing?.includes(id) ?? true,
    peer = (id: string) => rtc.peers.find((p) => p.id === id);
  /** All turned on equals "all", so people who join later are heard too. */
  function toggle(id: string) {
    const now = rtc.hearing ?? ids,
      next = now.includes(id) ? now.filter((x) => x !== id) : [...now, id];
    rtc.hear(ids.every((x) => next.includes(x)) ? null : next);
  }
  const mix = $derived(room.transport?.mix),
    react = $derived(canReact(room.room));
</script>

<div class="watch" role="group" aria-label={t('together.listen')}>
  <b class="lab">{t('together.listen')}</b><button
    type="button"
    class={['chip', 'all', { on: all }]}
    aria-pressed={all}
    onclick={() => rtc.hear(all ? [] : null)}
  >
    {t('together.all')}
  </button>
  <div class="who">
    {#each singers as s (s.part)}{const id = $derived(s.memberId!)}{const p = $derived(
        peer(id),
      )}{const live = $derived(on(id))}
      <button
        type="button"
        class={['chip', { on: live }]}
        aria-pressed={live}
        title={p && p.state !== 'connected' ? t('together.connecting') : undefined}
        onclick={() => toggle(id)}
      >
        <Avatar profile={s.profile} size={36} /><span class="cut">
          {stage.name(s)}
        </span>{#if !live || p?.muted}<VolumeX size={18} aria-hidden="true" />{:else}<i
            class={{ wait: p?.state !== 'connected' }}
            style:--c={colors[s.part]}
            style:--l={p?.level ?? 0}
            aria-hidden="true"
          >
            <u></u><u></u><u></u><u></u>
          </i>{/if}
      </button>{/each}
  </div>
  <span class="push"></span>
  {#if rtc.blocked}<Button variant="primary" onclick={() => void stage.allowSound()}>
      <Volume2 size={20} />{t('room.sound_enable')}
    </Button>{/if}
  {#if faces && react}<React
      onsend={(id) => room.send({ type: 'reaction', emoji: id })}
      onblocked={() => {}}
    />{:else if mix}<span class="music">
      <Music2 size={20} aria-hidden="true" /><Slider
        label={t('together.music')}
        hideLabel
        value={mix.instrumental}
        max={1.2}
        oninput={(instrumental) =>
          room.send({ type: 'set_mix', mix: { ...$state.snapshot(mix), instrumental } })}
      />
    </span>{/if}
  {#if react}<IconButton
      label={t('remote.react')}
      pressed={faces}
      aria-expanded={faces}
      onclick={() => (faces = !faces)}
    >
      <Smile />
    </IconButton>{/if}<IconButton label={t('together.more_controls')} onclick={onmore}>
    <Ellipsis />
  </IconButton>
</div>

<style>
  .watch {
    position: absolute;
    z-index: 5;
    left: 0;
    right: 0;
    bottom: 0;
    min-height: calc(84px * var(--scale));
    display: flex;
    align-items: center;
    gap: calc(10px * var(--scale));
    padding: 0 calc(48px * var(--scale));
    background: rgb(8 8 10 / 0.82);
    border-top: 1px solid rgb(255 255 255 / 0.1);
  }
  .lab {
    white-space: nowrap;
    margin-right: 6px;
  }
  .push {
    flex: 1;
  }
  .who {
    display: flex;
    gap: calc(6px * var(--scale));
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .chip {
    display: flex;
    align-items: center;
    gap: calc(10px * var(--scale));
    height: calc(52px * var(--scale));
    padding: 0 calc(18px * var(--scale)) 0 calc(8px * var(--scale));
    border-radius: 99px;
    font-weight: 700;
    color: rgb(255 255 255 / 0.66);
    flex: none;
    max-width: calc(220px * var(--scale));
  }
  .chip:hover {
    background: rgb(255 255 255 / 0.1);
  }
  .on {
    background: rgb(255 255 255 / 0.17);
    color: #fff;
  }
  .all {
    padding: 0 calc(20px * var(--scale));
  }
  .chip > :global(svg) {
    flex: none;
  }
  i {
    display: flex;
    align-items: flex-end;
    gap: 2px;
    height: 18px;
    flex: none;
  }
  u {
    width: 4px;
    border-radius: 2px;
    background: var(--c);
    height: calc(4px + 14px * var(--l) * var(--k));
    transition: height 0.09s linear;
  }
  u:nth-child(1) {
    --k: 0.6;
  }
  u:nth-child(2) {
    --k: 1;
  }
  u:nth-child(3) {
    --k: 0.78;
  }
  u:nth-child(4) {
    --k: 0.46;
  }
  .wait {
    opacity: 0.35;
  }
  .music {
    display: flex;
    align-items: center;
    gap: 12px;
    width: calc(150px * var(--scale));
    flex: none;
  }
  .music > :global(label) {
    flex: 1;
  }
  @media (max-width: 899px), (orientation: portrait) {
    .watch {
      flex-wrap: wrap;
      padding: 8px 12px calc(8px + env(safe-area-inset-bottom));
      gap: 6px;
    }
    .lab {
      display: none;
    }
    .who {
      flex: 1 1 calc(100% - 110px);
    }
    .push {
      flex: 0 0 100%;
      height: 0;
      margin: -3px 0;
    }
    .music {
      flex: 1;
      width: auto;
      padding-left: 10px;
    }
    .chip {
      height: 44px;
    }
  }
</style>
