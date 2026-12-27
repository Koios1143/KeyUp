<script lang="ts">
  import { ArrowRight } from '@lucide/svelte';
  import { onMount, tick } from 'svelte';
  import { go } from '@/app/router.svelte';
  import {
    api,
    ApiFail,
    type AppSettings,
    type Scenario,
    type Scenes,
    type SceneSettings,
  } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { isOnline } from '@/lib/rtc/topology';
  import { adjusted, diff, ICON, MAIN, word } from '@/lib/scene/scene';
  import { rounded } from '@/lib/songs/plate';
  import { prefs } from '@/lib/state/prefs.svelte';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Empty from '@/lib/ui/Empty.svelte';
  import { glide } from '@/lib/ui/motion';
  import { isLoopback } from '../room/invite';
  import { mirror } from '../settings/mirror';
  import PinSheet from '../settings/PinSheet.svelte';
  import { errorText } from '../settings/store.svelte';
  import Control from './Control.svelte';

  let all = $state.raw<Scenes | null>(null),
    s = $state.raw<AppSettings | null>(null),
    error = $state<string | null>(null),
    to = $state<Scenario | null>(null),
    tuning = $state(false),
    edit = $state<Partial<SceneSettings>>({}),
    busy = $state(false),
    pin = $state(false),
    panel = $state<HTMLElement>(),
    w = $state(0),
    h = $state(0);
  const now = $derived(all?.scenes.find((x) => x.id === all!.current)),
    pick = $derived(all?.scenes.find((x) => x.id === to) ?? now),
    here = $derived(pick?.id === all?.current);
  /** When the current scenario is selected, the current settings are compared with the defaults. */
  const next = $derived(
      pick && (here ? { native: pick.preset_native, settings: pick.preset } : pick),
    ),
    rows = $derived(now && next ? diff(now, next, s?.audio.mic_wiring === 'room') : []),
    after = $derived(next && adjusted(next, edit));
  const name = (x: Scenario) => t(`scene.name.${x}`);
  /** Slanted rows. The selected one sticks out to the left. */
  const slant = $derived(h * 0.19),
    shape = $derived(
      w && h
        ? rounded(
            [
              [slant, 0],
              [w, 0],
              [w - slant, h],
              [0, h],
            ],
            Math.min(prefs.ui.theme.radius_px, h / 5),
          )
        : '',
    );
  async function load() {
    error = null;
    try {
      const [a, b] = await Promise.all([api.scenes(), api.settings()]);
      all = a;
      s = b;
      to ??= a.current;
    } catch (e) {
      error = errorText(e);
    }
  }
  onMount(() => {
    if (session.isOwner) void load();
  });
  function choose(x: Scenario) {
    to = x;
    tuning = false;
    edit = {};
    if (matchMedia('(max-width: 899px)').matches)
      requestAnimationFrame(() => panel?.scrollIntoView({ behavior: glide(), block: 'nearest' }));
  }

  async function tune() {
    tuning = true;
    await tick();
    panel?.querySelector<HTMLElement>('li select, li button')?.focus();
  }
  /**
   * The browser on the host keeps its own copy of the monitoring settings, which must change
   * together.
   */
  function took(x: AppSettings) {
    if (isLoopback(location.hostname) && !session.info?.native_audio) mirror(x.audio);
  }
  async function use(back?: { id: Scenario; settings: SceneSettings }) {
    if (!all || !now || !pick || !after || busy) return;
    const old = { id: now.id, settings: now.settings },
      reset = here && !back,
      target = back?.id ?? pick.id,
      want = back?.settings ?? after.settings;
    if (want.lan && !now.settings.lan && (!session.me?.profile.has_pin || session.me.pin_weak)) {
      pin = true;
      return;
    }
    busy = true;
    try {
      const x = await api.switchScene(target, {
        ...(back ? { adjust: back.settings } : reset ? {} : { adjust: $state.snapshot(edit) }),
        ...(reset ? { reset } : {}),
      });
      await session.reload();
      took(x);
    } catch (e) {
      busy = false;
      if (e instanceof ApiFail && e.code === 'pin_too_short') pin = true;
      else toast(errorText(e), 'bad');
      return;
    }
    edit = {};
    tuning = false;
    to = target;
    await load();
    if (!back)
      toast(reset ? t('scene.restored') : t('scene.done', { name: name(target) }), 'info', {
        label: t('settings.undo'),
        run: () => void use(old),
      });
    if (!back && !reset && want.start === 'room' && want.online_rooms) await open();
    busy = false;
  }
  /** Open an online room if none is open, then go to the room page. */
  async function open() {
    try {
      if (!isOnline(room.room)) {
        const r = await api.createRoom(
          t('room.create_default', { name: session.me!.profile.name }),
          'together',
        );
        room.enter(r.code, { kind: 'remote' });
        if (import.meta.env.MODE === 'mock') {
          room.room = r;
          room.memberId = r.host ?? null;
        }
      }
      go('/room');
    } catch (e) {
      toast(t('scene.no_room', { e: errorText(e) }), 'bad');
    }
  }
</script>

<svelte:head><title>{t('scene.title')}</title></svelte:head>
<main class="page">
  {#if !session.isOwner}<Empty title={t('scene.owner')}>
      <Button href="/">{t('common.go_songs')}</Button>
    </Empty>
  {:else}
    <h1>{t('scene.title')}</h1>
    {#if error && !all}<Empty title={error}>
        <Button onclick={load}>{t('common.retry')}</Button>
      </Empty>
    {:else if !all || !pick || !next || !after || !now}<p class="dim" role="status">
        {t('common.loading')}
      </p>
    {:else}
      <div class="two">
        <div class="list" role="radiogroup" aria-label={t('scene.pick')}>
          {#each all.scenes as x, i (x.id)}{const Icon = $derived(ICON[x.id])}
            <label class={{ on: x.id === pick.id }}>
              <input
                class="sr"
                type="radio"
                name="scene"
                value={x.id}
                checked={x.id === pick.id}
                disabled={busy}
                onchange={() => choose(x.id)}
              />
              {#if i === 0}<span class="size" bind:clientWidth={w} bind:clientHeight={h}
                ></span>{/if}<i style:clip-path={shape ? `path('${shape}')` : null}></i>
              <span class="ic"><Icon size={26} /></span><span class="tx">
                <b>{name(x.id)}</b><small>{t(`scene.about.${x.id}`)}</small>
              </span>{#if x.id === all.current}<em>{t('scene.now')}</em>{/if}
            </label>
          {/each}
        </div>
        <section bind:this={panel} aria-live="polite">
          <h2>{name(pick.id)}</h2>
          <p class="dim">
            {here
              ? rows.length
                ? t('scene.custom', { n: rows.length })
                : t('scene.using')
              : rows.length
                ? t('scene.change', { n: rows.length })
                : t('scene.same')}
          </p>
          {#if rows.length}<ul>
              {#each rows as x (x)}<li>
                  <b>{t(`scene.item.${x}`)}</b><span class="old">{word(x, now)}</span><ArrowRight
                    size={18}
                    aria-hidden="true"
                  />{#if tuning}<span class="new">
                      <Control
                        item={x}
                        value={after}
                        onchange={(p) => (edit = { ...edit, ...p })}
                      />
                    </span>{:else}<b class="new">{word(x, after)}</b>{/if}
                </li>{/each}
            </ul>{:else if here}<ul>
              {#each MAIN as x (x)}<li class="is">
                  <b>{t(`scene.item.${x}`)}</b><span>{word(x, now)}</span>
                </li>{/each}
            </ul>{/if}
          <div class="say">
            {#if !here}<p>{t('scene.keep', { name: name(now.id) })}</p>
              {#if pick.used}<p>{t('scene.again', { name: name(pick.id) })}</p>{/if}{/if}
            {#if now.settings.online_rooms && !after.settings.online_rooms}<p class="warn">
                {t('scene.closes')}
              </p>{/if}
            {#if !here && after.settings.start === 'room' && after.settings.online_rooms}<p>
                {t('scene.opens')}
              </p>{/if}
          </div>
          <div class="act">
            {#if here}{#if rows.length}<Button {busy} onclick={() => use()}>
                  {t('scene.reset')}
                </Button>{/if}<Button href="/settings/scenario">{t('scene.more')}</Button>
            {:else}<Button variant="primary" {busy} onclick={() => use()}>
                {t('scene.go', { name: name(pick.id) })}
              </Button>{#if rows.length && !tuning}<Button
                  variant="ghost"
                  disabled={busy}
                  onclick={tune}
                >
                  {t('scene.tune', { n: rows.length })}
                </Button>{/if}{/if}
          </div>
        </section>
      </div>
    {/if}
  {/if}
</main>
<PinSheet
  bind:open={pin}
  title={t('settings.net.need_pin')}
  hint={t('settings.net.need_pin_hint')}
  ondone={() => void use()}
/>

<style>
  h1 {
    font-size: var(--t-2xl);
    margin-bottom: 28px;
  }
  h2 {
    font-size: calc(32px * var(--scale));
    font-weight: 900;
  }
  h2 + p {
    margin-top: 6px;
  }
  .two {
    display: grid;
    grid-template-columns: minmax(0, 0.82fr) minmax(0, 1fr);
    gap: clamp(36px, 6vw, 110px);
    align-items: start;
  }
  .list {
    display: grid;
    gap: calc(10px * var(--scale));
    padding-left: 22px;
  }
  label {
    position: relative;
    display: flex;
    align-items: center;
    gap: 18px;
    min-height: calc(96px * var(--scale));
    padding: 12px calc(40px * var(--scale));
    cursor: pointer;
    transition:
      translate 0.22s var(--ease),
      color 0.18s;
  }
  label i {
    position: absolute;
    z-index: -1;
    inset: 0;
    background: rgb(255 255 255 / 0.08);
    transition: background 0.18s;
  }
  label:hover i {
    background: rgb(255 255 255 / 0.14);
  }
  .size {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }
  .list {
    isolation: isolate;
  }
  .on {
    translate: -22px 0;
    color: #0c0c0f;
  }
  .on i,
  .on:hover i {
    background: #fff;
  }
  label:has(:focus-visible) {
    outline: 2px solid #fff;
    outline-offset: 3px;
    border-radius: 6px;
  }
  .ic {
    display: grid;
    flex: none;
  }
  .tx {
    min-width: 0;
    flex: 1;
  }
  .tx b {
    display: block;
    font-size: calc(23px * var(--scale));
    font-weight: 900;
    line-height: 1.35;
  }
  small {
    font-size: var(--t);
    opacity: 0.84;
    text-wrap: pretty;
  }
  em {
    flex: none;
    font-style: normal;
    font-weight: 700;
    opacity: 0.84;
  }
  ul {
    margin-top: 20px;
    border-bottom: 1px solid var(--line);
  }
  li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 0.95fr) 20px minmax(0, 1.25fr);
    align-items: center;
    gap: 4px 14px;
    min-height: calc(56px * var(--scale));
    padding: 8px 0;
    border-top: 1px solid var(--line);
  }
  li.is {
    grid-template-columns: minmax(0, 1fr) minmax(0, 2.4fr);
  }
  li b {
    font-weight: 700;
  }
  .old {
    color: var(--ink-3);
  }
  li > :global(svg) {
    color: var(--ink-2);
  }
  .say {
    display: grid;
    gap: 6px;
    margin-top: 20px;
    color: var(--ink-2);
    max-width: 60ch;
    text-wrap: pretty;
  }
  .warn {
    color: var(--warn);
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 22px;
  }
  @media (max-width: 899px) {
    h1 {
      font-size: var(--t-xl);
      margin-bottom: 18px;
    }
    .two {
      grid-template-columns: minmax(0, 1fr);
      gap: 32px;
    }
    .list {
      gap: 8px;
      padding-left: 12px;
    }
    label {
      min-height: 68px;
      padding: 8px 24px;
      gap: 14px;
    }
    .on {
      translate: -12px 0;
    }
    .tx b {
      font-size: 18px;
    }
    small {
      font-size: var(--t-xs);
    }
    h2 {
      font-size: 24px;
    }
    section {
      scroll-margin: calc(var(--top) + 16px) 0 calc(var(--bar-h) + 90px);
    }
  }
  @media (max-width: 599px) {
    li.is {
      grid-template-columns: minmax(0, 1fr) auto;
    }
    li:not(.is) {
      grid-template-columns: auto 20px minmax(0, 1fr);
      padding: 12px 0;
    }
    li:not(.is) > b:first-child {
      grid-column: 1 / -1;
    }
    .old {
      max-width: 42vw;
    }
    .act > :global(*) {
      flex: 1 1 100%;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    label {
      transition: none;
    }
  }
</style>
