<script lang="ts">
  import { untrack } from 'svelte';
  import { t } from '@/lib/i18n';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { go, router } from '@/app/router.svelte';
  import { hostName } from '@/lib/state/where.svelte';
  import { listen } from './sound.svelte';

  /** Taps are not accepted right after it appears: a double tap will not choose by accident. */
  const SETTLE = 300;
  listen.go = go;
  let open = $state(false),
    since = 0;
  const name = $derived(hostName()),
    why = $derived(listen.why);
  $effect(() => {
    if (listen.now) {
      if (!untrack(() => open)) since = performance.now();
      open = true;
    } else open = false;
  });
  $effect(() => {
    if (!open && untrack(() => listen.now)) listen.close();
  });
  $effect(() => {
    if (router.path !== '/login') untrack(() => listen.resume());
  });
  const ready = () => performance.now() - since > SETTLE;
  function here() {
    const a = listen.now;
    if (!a || !ready()) return;
    if (why === 'sign_in') listen.signIn();
    else void listen.here(a.want, a.host);
  }
</script>

<Sheet bind:open title={t('room.sound.title')} center>
  <ul aria-busy={listen.busy}>
    <li>
      <button type="button" disabled={listen.busy} onclick={() => ready() && listen.there()}>
        <b>{t('room.sound.host', { name })}</b><small>{t('room.sound.host_h')}</small>
      </button>
    </li>
    <li>
      <button
        type="button"
        disabled={listen.busy || why === 'off' || why === 'pending'}
        onclick={here}
      >
        <b>{t('room.sound.here')}</b><small>
          {listen.busy
            ? t('room.sound.opening')
            : why === 'off'
              ? t('room.sound.off_h', { name })
              : why === 'pending'
                ? t('error.approval_pending')
                : t(why ? 'room.sound.sign_in_h' : 'room.sound.here_h')}
        </small>
      </button>
    </li>
  </ul>
  {#if listen.error}<p class="bad" role="alert">{listen.error}</p>{:else}<p>
      {t('room.sound.keep')}
    </p>{/if}
</Sheet>

<style>
  ul {
    list-style: none;
    margin: 0 -12px;
    padding: 0;
  }
  li + li {
    border-top: 1px solid var(--line);
  }
  button {
    width: 100%;
    min-height: 76px;
    padding: 14px 12px;
    text-align: left;
    border-radius: 12px;
    transition: background 0.18s;
  }
  button:hover:enabled {
    background: var(--fill);
  }
  button:active:enabled {
    background: var(--fill-2);
  }
  button:disabled {
    cursor: default;
  }
  button:disabled b {
    color: var(--ink-3);
  }
  b {
    display: block;
    font-size: var(--t-lg);
    overflow-wrap: anywhere;
  }
  small {
    display: block;
    margin-top: 4px;
    color: var(--ink-2);
    font-size: var(--t-sm);
  }
  p {
    margin: 14px 0 0;
    color: var(--ink-2);
    font-size: var(--t-sm);
  }
  .bad {
    color: var(--warn);
  }
</style>
