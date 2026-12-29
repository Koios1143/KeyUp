<script lang="ts">
  import { Pencil } from '@lucide/svelte';
  import { ApiFail, fileUrl } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { router } from '@/app/router.svelte';
  import { askAdd } from './ask.svelte';
  import { ordered } from './ordered.svelte';
  import { which } from './which.svelte';

  /**
   * Taps are not accepted right after it appears: a finger heading elsewhere will not choose the
   * wrong one.
   */
  const SETTLE = 450,
    TYPING = 2500;
  let open = $state(false),
    shown = $state.raw(which.now),
    typing = $state(false),
    title = $state(''),
    artist = $state(''),
    busy = $state(false),
    since = 0,
    typed = -Infinity;
  const list = $derived(
      (shown?.asks_name?.guesses ?? []).filter(
        (g, i, l) =>
          g.title.trim() && l.findIndex((x) => x.title === g.title && x.artist === g.artist) === i,
      ),
    ),
    form = $derived(typing || !list.length);
  /**
   * Never appears on the stage; waits while the after-request panel or another dialog is open or
   * while typing.
   */
  const free = () =>
    router.path !== '/stage' &&
    !askAdd.now &&
    !ordered.item &&
    !ordered.waiting &&
    !document.querySelector('dialog[open]') &&
    performance.now() - typed > TYPING;
  const show = () => {
    const j = which.now;
    if (!j || !free()) return false;
    shown = j;
    typing = false;
    title = j.asks_name?.guesses[0]?.title ?? '';
    artist = j.asks_name?.guesses[0]?.artist ?? '';
    open = true;
    since = performance.now();
    return true;
  };
  $effect(() => which.watch());
  $effect(() => {
    const j = which.now;
    if (!j) {
      open = false;
      return;
    }
    if (open && shown?.id === j.id) {
      if (j.asks_name) shown = j;
      return;
    }
    open = false;
    let id: ReturnType<typeof setTimeout>;
    const wait = () => {
      if (!show()) id = setTimeout(wait, 400);
    };
    id = setTimeout(wait, 250);
    return () => clearTimeout(id);
  });
  // The user closed the screen.
  $effect(() => {
    if (!open && shown && which.now?.id === shown.id) {
      shown = null;
      which.later();
    }
  });
  function edit() {
    typing = true;
    which.held = true;
  }
  async function pick(a: string, b: string) {
    if (busy || !a.trim() || performance.now() - since < SETTLE) return;
    busy = true;
    which.held = true;
    try {
      await which.answer(a.trim(), b.trim());
      toast(t('queue.which.done', { title: a.trim() }));
    } catch (e) {
      toast(t(`error.${e instanceof ApiFail ? e.code : 'internal'}`), 'bad');
    } finally {
      busy = false;
    }
  }
</script>

<svelte:window oninput={() => (typed = performance.now())} />
<Sheet bind:open title={t('queue.which.title')} center>
  {#if shown}
    <div class="which">
      {#if shown.thumbnail && /^(data|https?):/.test(shown.thumbnail)}<img
          src={shown.thumbnail}
          alt=""
          referrerpolicy="no-referrer"
        />{:else if shown.thumbnail && shown.song_id}<img
          src={fileUrl(shown.song_id, shown.thumbnail)}
          alt=""
        />{/if}
      {#if form}
        <form
          onsubmit={(e) => {
            e.preventDefault();
            void pick(title, artist);
          }}
        >
          <Field
            label={t('import.form.title')}
            maxlength={300}
            required
            autocomplete="off"
            bind:value={title}
            oninput={() => (which.held = true)}
          />
          <Field
            label={t('import.form.artist')}
            hint={t('queue.which.artist_h')}
            maxlength={300}
            autocomplete="off"
            bind:value={artist}
            oninput={() => (which.held = true)}
          />
          <div class="foot">
            {#if list.length}<Button variant="ghost" onclick={() => (typing = false)}>
                {t('common.back')}
              </Button>{/if}<Button type="submit" variant="primary" {busy} disabled={!title.trim()}>
              {t('common.confirm')}
            </Button>
          </div>
        </form>
      {:else}
        <ul>
          {#each list as g (`${g.title}\n${g.artist}`)}<li>
              <button type="button" disabled={busy} onclick={() => pick(g.title, g.artist)}>
                <span><b>{g.title}</b><small>{g.artist || t('queue.which.no_artist')}</small></span>
              </button>
            </li>{/each}
          <li>
            <button type="button" class="own" disabled={busy} onclick={edit}>
              <span><b>{t('queue.which.own')}</b></span><Pencil size={18} />
            </button>
          </li>
        </ul>
      {/if}
      <p>{t('queue.which.hint')}</p>
    </div>
  {/if}
</Sheet>

<style>
  .which {
    display: grid;
    gap: 16px;
  }
  img {
    width: 100%;
    aspect-ratio: 16 / 9;
    max-height: 22dvh;
    object-fit: cover;
    border-radius: var(--radius);
    background: var(--fill);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li + li {
    border-top: 1px solid var(--line);
  }
  li button {
    width: 100%;
    min-height: 64px;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 8px;
    text-align: left;
    border-radius: 12px;
  }
  li button:hover {
    background: var(--fill);
  }
  li button:active {
    background: var(--fill-2);
  }
  li button > :global(svg) {
    color: var(--ink-3);
    flex: none;
  }
  span {
    flex: 1;
    min-width: 0;
  }
  b {
    display: block;
    font-size: var(--t-lg);
    overflow-wrap: anywhere;
  }
  small {
    display: block;
    margin-top: 2px;
    color: var(--ink-2);
    font-size: var(--t-sm);
    overflow-wrap: anywhere;
  }
  .own {
    min-height: 56px;
  }
  .own b {
    font-weight: 500;
    color: var(--ink-2);
  }
  form {
    display: grid;
    gap: 16px;
  }
  .foot {
    display: flex;
    gap: 10px;
    justify-content: flex-end;
  }
  p {
    margin: 0;
    color: var(--ink-2);
    font-size: var(--t-sm);
  }
  @media (max-width: 759px) {
    .foot > :global(*) {
      flex: 1;
    }
  }
</style>
