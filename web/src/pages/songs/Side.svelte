<script lang="ts">
  import { ChevronRight } from '@lucide/svelte';
  import { untrack } from 'svelte';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import PhoneCard from '@/stage/ui/PhoneCard.svelte';
  import Invite from '../room/Invite.svelte';
  import Mics from '../remote/Mics.svelte';
  import { isOnline } from '@/lib/rtc/topology';
  import { stageOn } from '../remote/start';
  import SideMics from './SideMics.svelte';

  /**
   * The panel on the left of the song selection page: expands when the mouse moves onto the handle
   * and collapses when it leaves. Pressing the handle (or using touch or keyboard) pins it open.
   */
  type Tab = 'mic' | 'phone' | 'join';
  let open = $state(false),
    pinned = $state(false),
    shown = $state(false),
    tab = $state<Tab>('mic'),
    el = $state<HTMLElement>(),
    wait: ReturnType<typeof setTimeout> | undefined;
  /** People in an online room each play and record on their own device. */
  const online = $derived(isOnline(room.room)),
    mics = $derived(session.microphone),
    elsewhere = $derived(!online && (!!session.info?.native_audio || stageOn(room.room))),
    tabs = $derived(
      ([...(mics ? ['mic'] : []), ...(session.phoneMic ? ['phone'] : []), 'join'] as Tab[]).map(
        (value) => ({ value, label: t(`songs.side.${value}`) }),
      ),
    ),
    now = $derived(tabs.some((x) => x.value === tab) ? tab : 'join');
  const hosted = $derived(!!room.room?.mics.some((m) => m.enabled));
  // Remove the content only after the collapse animation ends; a microphone being tested closes at
  // the same time.
  $effect(() => {
    if (open) {
      shown = true;
      return;
    }
    untrack(() => (pinned = false));
    const id = setTimeout(() => (shown = false), 320);
    return () => clearTimeout(id);
  });
  const later = (f: () => void, ms: number) => {
    clearTimeout(wait);
    wait = setTimeout(f, ms);
  };
  function enter(e: PointerEvent) {
    if (e.pointerType !== 'mouse') return;
    if (open) clearTimeout(wait);
    else if (!e.buttons) later(() => (open = true), 70);
  }
  /**
   * Do not collapse when the mouse leaves while a slider is being dragged or a dropdown is open.
   */
  function leave(e: PointerEvent) {
    if (e.pointerType !== 'mouse') return;
    if (!open) {
      clearTimeout(wait);
      return;
    }
    if (pinned || e.buttons || document.activeElement?.closest('select')) return;
    later(() => (open = false), 380);
  }
  function toggle() {
    clearTimeout(wait);
    if (open && pinned) open = false;
    else open = pinned = true;
  }
  function outside(e: PointerEvent) {
    if (open && !el?.contains(e.target as Node)) {
      clearTimeout(wait);
      open = false;
    }
  }
  function released(e: PointerEvent) {
    if (
      open &&
      !pinned &&
      e.pointerType === 'mouse' &&
      !el?.contains(document.elementFromPoint(e.clientX, e.clientY))
    )
      later(() => (open = false), 380);
  }
  function onkeydown(e: KeyboardEvent) {
    if (!open || e.target instanceof HTMLOptionElement) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopImmediatePropagation();
      open = false;
      if (el?.contains(document.activeElement)) el.querySelector<HTMLElement>('.grip')?.focus();
    } else if (el?.contains(e.target as Node)) e.stopPropagation();
  }
</script>

<svelte:window
  onkeydowncapture={onkeydown}
  onpointerdown={outside}
  onpointerup={released}
  onblur={() => clearTimeout(wait)}
/>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<aside
  bind:this={el}
  class={{ open }}
  aria-label={t('songs.side.title')}
  onpointerenter={enter}
  onpointerleave={leave}
  onchange={(e) => {
    if (e.target instanceof HTMLSelectElement) e.target.blur();
  }}
>
  <div class="glass panel" id="song-side" inert={!open}>
    {#if open || shown}
      <Segmented
        label={t('songs.side.title')}
        value={now}
        options={tabs}
        onchange={(v) => (tab = v)}
      />
      <div class="body">
        {#if now === 'phone'}<PhoneCard early={!elsewhere} />
        {:else if now === 'join'}{#if room.room}<Invite room={room.room} />{:else}<p class="dim">
              {t('common.loading')}
            </p>{/if}
        {:else if elsewhere}<Mics />{#if !hosted}<p class="dim">
              {t('stage.mic.none')}
            </p>{/if}{#if session.isOwner}<div class="more">
              <Button href="/settings/audio?f=mics">
                {t(hosted ? 'songs.side.devices' : 'stage.mic.add')}
              </Button>
            </div>{/if}
        {:else}<SideMics />{/if}
      </div>
    {/if}
  </div>
  <button
    type="button"
    class="glass grip"
    aria-label={t('songs.side.title')}
    title={open ? undefined : t('songs.side.title')}
    aria-expanded={open}
    aria-controls="song-side"
    onclick={toggle}
  >
    <ChevronRight size={20} />
  </button>
</aside>

<style>
  aside {
    --w: min(calc(420px * var(--scale)), calc(100vw - 72px));
    position: absolute;
    z-index: 6;
    left: 0;
    top: calc(var(--nav-h) + 12px);
    width: var(--w);
    max-height: calc(100% - var(--nav-h) - var(--bar-h) - 28px);
    display: flex;
    transform: translateX(-100%);
    transition: transform 0.3s var(--ease);
  }
  aside.open {
    transform: none;
    transition-duration: 0.5s;
  }
  .panel {
    width: 100%;
    min-height: 300px;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
    padding: 18px 0 0 var(--gut);
    border-radius: 0 var(--radius-lg) var(--radius-lg) 0;
    border-left: 0;
    background: rgb(12 12 14 / max(var(--glass-alpha), 0.78));
  }
  .body {
    width: 100%;
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 14px 24px 22px 0;
    opacity: 0;
    translate: -16px 0;
    transition:
      opacity 0.15s,
      translate 0.15s;
  }
  .open .body {
    opacity: 1;
    translate: 0;
    transition:
      opacity 0.3s 0.08s,
      translate 0.5s 0.04s var(--ease);
  }
  .grip {
    position: absolute;
    left: 100%;
    top: 26px;
    display: grid;
    place-items: center;
    width: calc(26px * var(--scale));
    height: calc(60px * var(--scale));
    padding: 0;
    border-left: 0;
    border-radius: 0 12px 12px 0;
    color: var(--ink-2);
    transition:
      color 0.18s,
      background 0.18s;
  }
  .grip::after {
    content: '';
    position: absolute;
    inset: -18px -14px -18px 0;
  }
  .grip:hover,
  .open .grip {
    color: var(--ink);
  }
  .grip :global(svg) {
    transition: rotate 0.4s var(--ease);
  }
  .open .grip :global(svg) {
    rotate: 180deg;
  }
  .more {
    margin-top: 18px;
  }
  .body :global(.invite) {
    flex-direction: column;
    align-items: flex-start;
    gap: 18px;
  }
  .body :global(.invite > svg) {
    width: calc(200px * var(--scale));
  }
  .body :global(.scan svg) {
    width: calc(200px * var(--scale));
  }
  :global(.calm-motion) aside,
  :global(.reduce-motion) aside {
    transition: none;
  }
  @media (max-height: 520px) {
    .grip {
      top: 8px;
    }
    .panel {
      min-height: 0;
      padding-top: 10px;
    }
  }
</style>
