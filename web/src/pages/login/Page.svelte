<script lang="ts">
  import { Lock, UserPlus, X } from '@lucide/svelte';
  import { onMount, tick } from 'svelte';
  import { router } from '@/app/router.svelte';
  import { api, ApiFail, type Profile } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import { glide } from '@/lib/ui/motion';
  import Button from '@/lib/ui/Button.svelte';
  import { badgeName } from '@/lib/ui/card/badges';
  import { tones } from '@/lib/ui/card/color';
  import { patternUrl } from '@/lib/ui/card/pattern';
  import Empty from '@/lib/ui/Empty.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Logo from '@/lib/ui/Logo.svelte';
  import ProfileCard from '@/lib/ui/ProfileCard.svelte';
  import { room } from '@/lib/state/room.svelte';
  import { readCode } from '../room/invite';
  import Create from './Create.svelte';
  import PinPad from './PinPad.svelte';
  import { leave } from './where';

  /** No room code to enter when arriving from an invite link. */
  const invited = /^\/r\/(\w+)/.exec(router.query.get('next') ?? '')?.[1] ?? '';
  const next = router.query.get('next'),
    convert = router.query.has('convert') && session.isGuest && !session.isPending,
    LAST = 'kara_last_profile';
  let step = $state<'pick' | 'pin' | 'create'>(convert ? 'create' : 'pick'),
    list = $state.raw<Profile[] | null>(null),
    failed = $state(false),
    at = $state(0),
    busy = $state(false),
    error = $state<string | null>(null),
    guestName = $state(''),
    nextGuest = $state(''),
    guestCode = $state(invited),
    askCode = $state(!!session.info?.outside),
    codeError = $state<string | null>(null),
    row = $state<HTMLElement>();
  const who = $derived(list?.[at] ?? null),
    canCreate = $derived(session.info?.features.accounts !== false || session.isOwner),
    canGuest = $derived(session.info?.features.guests !== false);
  /** The host turned this feature off while the form was being filled in. */
  const off = $derived(step === 'create' && !canCreate ? 'profile.login.create_off' : null);
  const last = (() => {
    try {
      return localStorage.getItem(LAST);
    } catch {
      return null;
    }
  })();

  async function load() {
    failed = false;
    try {
      list = await api.profiles();
    } catch {
      failed = true;
      return;
    }
    at = Math.max(
      0,
      list.findIndex((p) => p.id === last),
    );
    if (!list.length && canCreate && step === 'pick') step = 'create';
    await tick();
    if (step === 'pick') focus(at);
  }
  /**
   * The name assigned when the name is left empty. If it cannot be read, the field just has no
   * placeholder.
   */
  const suggest = async () => {
    try {
      nextGuest = (await api.nextGuest()).name;
    } catch {
      nextGuest = '';
    }
  };
  onMount(() => {
    void load();
    if (canGuest) void suggest();
  });
  const focus = (i: number) => {
    const b = row?.querySelectorAll('button')[i];
    b?.focus();
    b?.scrollIntoView({ inline: 'center', block: 'nearest', behavior: glide() });
  };
  const done = () => {
    try {
      if (session.me && (!session.isGuest || session.isPending))
        localStorage.setItem(LAST, session.me.profile.id);
    } catch {
      /* Ignore */
    }
    leave(next);
  };
  async function back() {
    step = 'pick';
    error = null;
    busy = false;
    await tick();
    focus(at);
  }

  async function login(p: Profile, pin?: string) {
    busy = true;
    error = null;
    try {
      session.signIn(await api.login(p.id, pin));
      done();
    } catch (e) {
      const c = e instanceof ApiFail ? e.code : 'internal';
      error =
        c === 'unauthorized'
          ? t('profile.login.pin_wrong')
          : c === 'rate_limited'
            ? t('profile.login.locked')
            : c === 'forbidden'
              ? t(p.role === 'owner' ? 'profile.login.host_only' : 'profile.login.no_pin')
              : t(`error.${c}`);
      if (c === 'unauthorized' && !pin) {
        step = 'pin';
        error = null;
      }
    }
    busy = false;
  }
  function pick(i: number) {
    at = i;
    error = null;
    const p = list![i];
    if (p.has_pin) step = 'pin';
    else void login(p);
  }
  async function asGuest(e: SubmitEvent) {
    e.preventDefault();
    if (busy) return;
    busy = true;
    error = codeError = null;
    const c = askCode ? readCode(guestCode) : '';
    try {
      session.signIn(await api.guest(guestName.trim(), c || undefined));
      if (c) room.enter(c, { name: session.me?.profile.name ?? null, kind: 'remote' });
      done();
    } catch (x) {
      // Guests connecting from an external network need the room code. The first time only shows
      // the field; a later failure says the code is wrong.
      const e = x instanceof ApiFail ? x.code : 'internal';
      if (e === 'room_code_required') {
        codeError = c ? t('profile.login.code_bad') : askCode ? t('profile.login.code_need') : null;
        askCode = true;
      } else error = t(`error.${e}`);
    }
    busy = false;
  }
  function onkeydown(e: KeyboardEvent) {
    if (document.querySelector('dialog[open]')) return;
    if (e.key === 'Escape' && step !== 'pin') {
      e.preventDefault();
      if (step === 'pick' || !list?.length || convert) leave(next);
      else back();
      return;
    }
    if (step !== 'pick' || !list?.length) return;
    const inRow = row?.contains(document.activeElement);
    if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
      if (!inRow && document.activeElement !== document.body) {
        step2(e);
        return;
      }
      e.preventDefault();
      focus(
        Math.min(list.length - 1, Math.max(0, inRow ? at + (e.key === 'ArrowRight' ? 1 : -1) : at)),
      );
    } else if (e.key === 'ArrowDown' && inRow) {
      e.preventDefault();
      document.querySelector<HTMLElement>('[data-acts] button')?.focus();
    } else if (e.key === 'ArrowUp' && !inRow) {
      e.preventDefault();
      focus(at);
    }
  }
  /** Move left and right between the buttons below. */
  function step2(e: KeyboardEvent) {
    const b = [...document.querySelectorAll<HTMLElement>('[data-acts] button')],
      i = b.indexOf(document.activeElement as HTMLElement);
    if (i >= 0) {
      e.preventDefault();
      b[Math.min(b.length - 1, Math.max(0, i + (e.key === 'ArrowRight' ? 1 : -1)))].focus();
    }
  }
</script>

<svelte:window {onkeydown} />
<svelte:head><title>{t('common.sign_in')}</title></svelte:head>

<main class={step}>
  {#if step !== 'create' && who}{#key who.id}<div
        class="bg"
        style:background-image="url('{who.banner ??
          patternUrl(who.card.pattern, who.card.color, who.id, 2)}')"
      ></div>{/key}
    <div class="veil"></div>{/if}
  <div class="x">
    <IconButton label={t('common.close')} onclick={() => leave(next)}><X /></IconButton>
  </div>

  {#if off}<Empty title={t(off)}>
      <Button variant="primary" onclick={() => (convert || !list?.length ? leave(next) : back())}>
        {t('common.back')}
      </Button>
    </Empty>
  {:else if step === 'create'}<section class="mid">
      <Create
        {convert}
        code={invited}
        taken={list?.length ?? 0}
        onback={() => (convert || !list?.length ? leave(next) : back())}
        ondone={done}
      />
    </section>
  {:else if failed}<Empty title={t('profile.login.load_failed')} hint={t('error.offline')}>
      <Button onclick={load}>{t('common.retry')}</Button>
    </Empty>
  {:else if step === 'pin' && who}
    <section class="mid pinbox">
      <div class="big"><ProfileCard profile={who} layout="portrait" size="lg" /></div>
      <div class="small"><ProfileCard profile={who} layout="compact" size="md" /></div>
      <div class="pp">
        <h1>{t('profile.login.pin_title')}</h1>
        <PinPad {busy} {error} onsubmit={(p) => login(who, p)} onback={back} /><Button
          variant="ghost"
          onclick={back}
        >
          {t('common.back')}
        </Button>
      </div>
    </section>
  {:else if list}
    <div class="logo"><Logo size={26} word /></div>
    <section class="pick">
      <h1>{t(list.length ? 'profile.login.title' : 'profile.login.empty')}</h1>
      <div
        class="row"
        bind:this={row}
        role="group"
        aria-label={t('profile.login.scroll')}
        style:--n={list.length}
      >
        {#each list as p, i (p.id)}{const c = $derived(tones(p.card.color))}
          <button
            class={{ on: at === i }}
            style:--c={c.base}
            style:--ci={c.ink}
            style:--d={c.deep}
            onfocus={() => (at = i)}
            onpointerenter={(e) => {
              if (e.pointerType === 'mouse') at = i;
            }}
            onclick={() => pick(i)}
            disabled={busy}
          >
            <span class="in">
              <span class="face">
                {#if p.avatar}<img src={p.avatar} alt="" />{:else}<i aria-hidden="true">
                    {[...p.name][0]?.toUpperCase()}
                  </i>{/if}
              </span><span class="foot">
                <b>{p.name}</b><small>
                  {#if p.has_pin}<Lock
                      size={14}
                      strokeWidth={2.5}
                      aria-label={t('profile.login.has_pin')}
                    />{/if}{p.pending
                    ? t('profile.pending.tag')
                    : t('profile.level', { n: p.level })}{#if badgeName(p.title)}<em class="cut">
                      {badgeName(p.title)}
                    </em>{/if}
                </small>
              </span>
            </span>
          </button>{/each}
      </div>
      <p class="err" role="alert">{error ?? ''}</p>
      <div class="acts" data-acts>
        {#if canCreate}<Button onclick={() => (step = 'create')}>
            <UserPlus size={20} />{t('profile.login.create')}
          </Button>{/if}
        {#if canGuest}<form class="guest" onsubmit={asGuest}>
            <Field
              label={t('profile.login.guest_name')}
              bind:value={guestName}
              placeholder={nextGuest}
              maxlength={24}
              autocomplete="off"
              enterkeyhint="go"
            />
            {#if askCode}<Field
                label={t('profile.login.code')}
                hint={t('profile.login.code_hint')}
                bind:value={guestCode}
                inputmode="numeric"
                autocomplete="off"
                error={codeError}
              />{/if}
            <Button type="submit" {busy}>{t('profile.login.guest')}</Button>
            <p class="dim">{t('profile.login.guest_hint')}</p>
          </form>{/if}
      </div>
    </section>
  {/if}
</main>

<style>
  main {
    position: relative;
    min-height: 100dvh;
    display: grid;
    align-items: center;
    overflow: hidden;
    isolation: isolate;
  }
  .bg,
  .veil {
    position: absolute;
    inset: 0;
    z-index: -1;
  }
  .bg {
    background-size: cover;
    background-position: center;
    opacity: 0.5;
    animation: in 0.5s var(--ease);
  }
  @keyframes in {
    from {
      opacity: 0;
    }
  }
  .veil {
    background: linear-gradient(rgb(6 6 7 / 0.72), rgb(6 6 7 / 0.55) 40%, rgb(6 6 7 / 0.94));
  }
  .pin .veil {
    background: rgb(6 6 7 / 0.8);
  }
  .logo {
    position: absolute;
    z-index: 2;
    left: var(--gut);
    top: calc(29px + env(safe-area-inset-top));
  }
  .x {
    position: absolute;
    z-index: 2;
    right: calc(var(--gut) - 8px);
    top: calc(20px + env(safe-area-inset-top));
  }
  h1 {
    text-align: center;
  }
  .pick {
    display: grid;
    justify-items: center;
    gap: clamp(18px, 3.4dvh, 48px);
    padding: 68px 0 24px;
  }
  .pick h1 {
    font-size: var(--t-2xl);
  }
  /*
   * Slanted bars side by side, with the selected one expanded. The slant matches the singer card.
   */
  .row {
    --hgt: clamp(240px, 40dvh, 1100px);
    --narrow: clamp(104px, 10.5vw, 420px);
    --wide: clamp(230px, 24vw, 940px);
    display: flex;
    gap: 8px;
    max-width: 100vw;
    overflow-x: auto;
    scrollbar-width: none;
    padding: 8px calc(var(--hgt) * 0.12 + var(--gut));
  }
  .row button {
    position: relative;
    flex: none;
    width: var(--narrow);
    height: var(--hgt);
    overflow: hidden;
    border-radius: 12px;
    background: var(--c);
    color: var(--ci);
    transform: skewX(-13.5deg);
    transition: width 0.38s var(--ease);
    text-align: left;
  }
  .row .on {
    width: var(--wide);
  }
  /* Unselected bars only dim the artwork; the name and level stay full white. */
  .face::after {
    content: '';
    position: absolute;
    inset: 0;
    background: rgb(6 6 7 / 0.42);
    transition: opacity 0.25s;
  }
  .on .face::after {
    opacity: 0;
  }
  .row button:focus-visible {
    outline-offset: 4px;
    border-radius: 12px;
  }
  .in {
    position: absolute;
    inset: 0 calc(var(--hgt) * -0.13);
    transform: skewX(13.5deg);
  }
  .face {
    position: absolute;
    inset: 0;
  }
  .face img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .face i {
    display: grid;
    place-items: center;
    height: 82%;
    font-style: normal;
    font-weight: 900;
    font-size: calc(var(--narrow) * 0.62);
    line-height: 1;
    transition: font-size 0.38s var(--ease);
  }
  .on .face i {
    font-size: calc(var(--narrow) * 1.15);
  }
  .foot {
    position: absolute;
    inset: auto 0 0;
    padding: calc(var(--hgt) * 0.16) calc(var(--hgt) * 0.22 + 6px) calc(18px * var(--scale))
      calc(var(--hgt) * 0.1 + 16px);
    background: linear-gradient(transparent, var(--d) 62%);
    color: #fff;
  }
  .foot b {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
    font-weight: 900;
    font-size: max(16px, calc(var(--narrow) * 0.125));
    line-height: 1.2;
  }
  .on .foot b {
    font-size: max(20px, calc(var(--narrow) * 0.175));
  }
  small {
    display: flex;
    align-items: center;
    gap: 5px;
    margin-top: 4px;
    font-size: max(14px, calc(var(--narrow) * 0.085));
    white-space: nowrap;
  }
  em {
    display: none;
    font-style: normal;
    margin-left: 8px;
  }
  .on em {
    display: block;
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  .pick .acts {
    justify-content: center;
    align-items: start;
    gap: 24px;
    padding: 0 var(--gut);
  }
  .pick .acts > :global(button) {
    margin-top: calc(var(--t) * 1.5 + 6px);
  }
  .guest {
    display: grid;
    grid-template-columns: minmax(0, calc(230px * var(--scale))) auto;
    gap: 8px 10px;
    align-items: start;
  }
  .guest > :global(button) {
    grid-area: 1 / 2;
    align-self: end;
    min-height: 48px;
  }
  .guest > :global(div) {
    grid-column: 1;
  }
  .guest p {
    grid-column: 1 / -1;
    max-width: 42ch;
    font-size: var(--t-xs);
  }
  .err {
    min-height: 1.5em;
    margin: -20px 0;
    color: var(--bad);
    font-weight: 700;
    text-align: center;
  }
  .mid {
    width: min(1320px, 100%);
    margin: 0 auto;
    padding: 88px var(--gut) 48px;
  }
  .pinbox {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: clamp(32px, 7vw, 140px);
  }
  .pp {
    display: grid;
    justify-items: center;
    gap: 22px;
  }
  .small {
    display: none;
  }
  @media (min-width: 760px) and (max-height: 520px) {
    .pick {
      gap: 12px;
      padding: 14px 0 12px;
    }
    .pick h1 {
      font-size: var(--t-xl);
    }
    .row {
      --hgt: clamp(170px, 48dvh, 260px);
      --narrow: 96px;
    }
    .foot {
      background: linear-gradient(transparent, var(--d) 38%);
    }
    .err:empty {
      display: none;
    }
    .mid {
      padding-block: 20px;
    }
    /* The PIN pad fits on screen at once. */
    .mid.pinbox {
      padding-block: 10px;
    }
    .big {
      display: none;
    }
    .small {
      display: block;
    }
    .pp {
      grid-template-columns: auto auto;
      justify-content: center;
      gap: 6px 8px;
    }
    .pp > :global(:not(button)) {
      grid-column: 1 / -1;
    }
    .pp h1 {
      font-size: var(--t-lg);
    }
  }
  @media (max-width: 759px) {
    .pick {
      padding: calc(72px + env(safe-area-inset-top)) 0 32px;
      align-content: center;
    }
    .pick h1 {
      font-size: 28px;
    }
    .row {
      --hgt: 46dvh;
      --narrow: 96px;
      --wide: 212px;
      gap: 6px;
      justify-self: stretch;
    }
    .pick .acts {
      flex-direction: column-reverse;
      align-items: stretch;
      width: 100%;
      gap: 14px;
    }
    .pick .acts > :global(button) {
      margin: 0;
    }
    .guest {
      grid-template-columns: minmax(0, 1fr) auto;
    }
    .row {
      --hgt: 38dvh;
    }
    .pinbox {
      flex-direction: column;
      gap: 28px;
    }
    .big {
      display: none;
    }
    .small {
      display: block;
    }
  }
</style>
