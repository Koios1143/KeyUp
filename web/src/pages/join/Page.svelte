<script lang="ts">
  import { untrack } from 'svelte';
  import { go, router } from '@/app/router.svelte';
  import { api, ApiFail, fileUrl, type Room } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { isOnline } from '@/lib/rtc/topology';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import { ConnectionCheck } from '@/lib/net-check';
  import EnterCode from '../room/EnterCode.svelte';

  let { params }: { params: Record<string, string> } = $props();
  const NAME = 'kara_guest_name',
    code = $derived(params.code.trim());
  let r = $state.raw<Room | null>(null),
    error = $state<string | null>(null),
    busy = $state(false),
    other = $state(false),
    name = $state(remembered()),
    nextName = $state('');
  const me = $derived(session.me?.profile ?? null),
    guests = $derived(
      session.info?.features.guests !== false && session.info?.features.accounts !== undefined,
    );
  const people = $derived.by(() => {
    const seen = new Set<string>();
    return (r?.members ?? []).filter(
      (m) => m.connected && m.profile && !seen.has(m.profile.id) && seen.add(m.profile.id),
    );
  });
  // The name is passed in the # part (when switching from http to https), so it does not reach
  // server logs.
  function remembered() {
    const h = new URLSearchParams(location.hash.slice(1)).get('n');
    if (h) return h.slice(0, 24);
    try {
      return localStorage.getItem(NAME) ?? '';
    } catch {
      return '';
    }
  }

  // Without signing in the server does not reveal the room's contents, so ask for a name first.
  const known = $derived(!!me);
  async function load(c: string) {
    r = null;
    error = null;
    if (!session.me) return;
    try {
      const x = await api.room(c);
      if (c === code) r = x;
    } catch (e) {
      if (c === code) error = e instanceof ApiFail ? e.code : 'internal';
    }
  }
  $effect(() => {
    void known;
    const c = code;
    if (!untrack(() => busy)) void load(c);
  });
  // The name given when left blank. If it cannot be read, the field just has no placeholder.
  $effect(() => {
    const c = code;
    if ((!known || other) && guests)
      api.nextGuest(c).then(
        (x) => {
          if (c === code) nextName = x.name;
        },
        () => (nextName = ''),
      );
  });
  async function join() {
    if (busy || (me && !r)) return;
    const asGuest = !me || other,
      n = name.trim();
    busy = true;
    try {
      if (asGuest) {
        session.signIn(await api.guest(n, code));
        try {
          if (n) localStorage.setItem(NAME, n);
          else localStorage.removeItem(NAME);
        } catch {
          /* Private browsing */
        }
      }
      const at = r ?? (await api.room(code));
      if (import.meta.env.MODE !== 'mock')
        room.enter(at.code, { name: n || (session.me?.profile.name ?? null), kind: 'remote' });
      // In an online room, go to the room page first to join the call; people on site go straight
      // to picking songs.
      const mic = router.query.get('mic') === '1';
      go(
        mic ? '/remote?mic=1' : at.mode === 'together' ? '/stage' : isOnline(at) ? '/room' : '/',
        true,
      );
      toast(t('room.join.joined', { name: at.name }));
    } catch (e) {
      error = e instanceof ApiFail ? e.code : 'internal';
    }
    busy = false;
  }
  const next = $derived(`/login?next=${encodeURIComponent(location.pathname + location.search)}`),
    song = $derived(r?.current?.song);
</script>

<svelte:head><title>{t('room.join.enter')}</title></svelte:head>
<main>
  {#if song?.cover}<div
      class="bg"
      style:background-image={`url("${fileUrl(song.id, song.cover.path)}")`}
      style:background-color={song.color ?? '#1a1a1f'}
    ></div>{/if}
  <div class="col">
    {#if error === 'not_found' || error === 'invalid_input' || error === 'room_code_required'}
      <h1>{t('room.join.wrong', { code })}</h1>
      <p class="dim">{t('room.join.wrong_hint')}</p>
      <EnterCode />
    {:else if error}
      <h1>{t('room.join.failed')}</h1>
      <p class="dim" role="alert">{t(`error.${error}` as 'error.internal')}</p>
      <div><Button variant="primary" onclick={() => load(code)}>{t('common.retry')}</Button></div>
      <ConnectionCheck {code} auto />
    {:else if !r && me}<p class="dim" role="status">{t('common.loading')}</p>
    {:else}
      <div>
        <h1>{r ? t('room.join.title', { name: r.name }) : t('room.join.enter')}</h1>
        <p class="dim num">{t('room.code')} {r?.code ?? code}</p>
      </div>
      {#if r}<div class="here">
          {#if people.length}<span class="faces">
              {#each people.slice(0, 6) as m (m.id)}<Avatar profile={m.profile} size={44} />{/each}
            </span><span>
              <b>{t('room.join.here', { n: people.length })}</b><small class="cut">
                {people.map((m) => m.profile!.name).join(t('common.sep.and'))}
              </small>
            </span>{:else}<span class="dim">{t('room.join.empty')}</span>{/if}
        </div>{/if}
      {#if song}<p class="dim cut">{t('room.join.now')}{t('common.sep.colon')}{song.title}</p>{/if}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void join();
        }}
      >
        {#if me && !other}
          <Button type="submit" variant="primary" wide {busy}>
            {t('room.join.as', { name: me.name })}
          </Button>{#if guests}<Button variant="ghost" onclick={() => (other = true)}>
              {t('room.join.other')}
            </Button>{/if}
        {:else if guests}
          <Field
            bind:value={name}
            label={t('room.join.name')}
            hint={t('room.join.name_hint')}
            placeholder={nextName}
            maxlength={24}
            autocomplete="nickname"
            enterkeyhint="go"
          /><Button type="submit" variant="primary" wide {busy}>{t('room.join.go')}</Button><Button
            variant="ghost"
            href={next}
          >
            {t('room.join.sign_in')}
          </Button>
        {:else}<p>{t('room.join.no_guests')}</p>
          <Button variant="primary" wide href={next}>{t('room.join.sign_in')}</Button>{/if}
      </form>
      <details><summary>{t('link.check.title')}</summary><ConnectionCheck {code} /></details>
    {/if}
  </div>
</main>

<style>
  main {
    position: relative;
    min-height: 100dvh;
    display: grid;
    align-items: end;
    padding: 24px var(--gut) calc(40px + env(safe-area-inset-bottom));
  }
  .bg {
    position: absolute;
    inset: 0;
    background-size: cover;
    background-position: center;
    -webkit-mask: linear-gradient(rgb(0 0 0 / 0.75), transparent 62%);
    mask: linear-gradient(rgb(0 0 0 / 0.75), transparent 62%);
  }
  .col {
    position: relative;
    display: grid;
    gap: 22px;
    width: 100%;
    max-width: 420px;
    margin: 0 auto;
  }
  h1 {
    font-size: calc(32px * var(--scale));
    overflow-wrap: anywhere;
  }
  .here {
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .faces {
    display: flex;
    flex: none;
  }
  .faces > :global(* + *) {
    margin-left: -12px;
  }
  .here b,
  .here small {
    display: block;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  form {
    display: grid;
    gap: 12px;
  }
  summary {
    display: inline-flex;
    align-items: center;
    min-height: 44px;
    color: var(--ink-2);
    font-weight: 700;
    cursor: pointer;
  }
  summary:hover {
    color: var(--ink);
  }
  details[open] summary {
    margin-bottom: 6px;
  }
  @media (min-width: 760px) {
    main {
      align-items: center;
    }
  }
</style>
