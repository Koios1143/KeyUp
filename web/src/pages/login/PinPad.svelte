<script lang="ts">
  import { ArrowRight, Delete } from '@lucide/svelte';
  import { tick } from 'svelte';
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  /**
   * Numeric keypad. Works with mouse, touch, a physical keyboard and arrow keys; arrow keys move
   * between cells.
   */
  let {
    busy,
    error,
    onsubmit,
    onback,
  }: { busy: boolean; error: string | null; onsubmit: (pin: string) => void; onback: () => void } =
    $props();
  /** Older PINs may contain letters; a text field brings up the regular phone keyboard. */
  let pin = $state(''),
    el = $state<HTMLElement>(),
    letters = $state(false),
    form = $state<HTMLFormElement>();
  async function swap() {
    letters = !letters;
    pin = '';
    typed = false;
    await tick();
    if (letters) form?.querySelector('input')?.focus();
  }
  let typed = false;
  const keys = ['1', '2', '3', '4', '5', '6', '7', '8', '9', 'del', '0', 'ok'];
  $effect(() => {
    if (error) pin = '';
  });
  $effect(() =>
    el?.querySelector<HTMLElement>('[data-k="5"]')?.focus({ focusVisible: false } as FocusOptions),
  );
  const press = (k: string) => {
    if (busy) return;
    if (k === 'del') pin = pin.slice(0, -1);
    else if (k === 'ok') {
      if (pin.length >= 4) onsubmit(pin);
    } else if (pin.length < 32) pin += k;
  };
  function onkeydown(e: KeyboardEvent) {
    if (letters) {
      if (e.key === 'Escape' && !e.isComposing) {
        e.preventDefault();
        onback();
      }
      return;
    }
    const i = keys.indexOf((e.target as HTMLElement).dataset?.k ?? ''),
      d: Record<string, number> = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -3, ArrowDown: 3 };
    if (e.key in d) {
      const to = i < 0 ? 4 : i + d[e.key];
      if (
        keys[to] &&
        !(e.key === 'ArrowLeft' && i % 3 === 0) &&
        !(e.key === 'ArrowRight' && i % 3 === 2)
      ) {
        e.preventDefault();
        el?.querySelector<HTMLElement>(`[data-k="${keys[to]}"]`)?.focus();
      }
    } else if (e.key === 'Escape') {
      e.preventDefault();
      onback();
    } else if (e.key === 'Backspace') press('del');
    // Pressing Enter right after typing the digits submits, without moving to the sign-in key.
    else if (e.key === 'Enter' && typed) {
      e.preventDefault();
      press('ok');
    } else if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && e.key !== ' ') {
      typed = true;
      press(e.key);
      return;
    } else return;
    if (e.key.startsWith('Arrow')) typed = false;
  }
</script>

<svelte:window {onkeydown} />
{#if letters}
  <form
    bind:this={form}
    onsubmit={(e) => {
      e.preventDefault();
      press('ok');
    }}
  >
    <Field
      label={t('profile.login.pin_text')}
      type="password"
      autocomplete="current-password"
      autocapitalize="none"
      spellcheck="false"
      maxlength={32}
      bind:value={pin}
      {error}
    />
    <Button type="submit" variant="primary" {busy} disabled={pin.length < 4} wide>
      {t('profile.login.pin_ok')}
    </Button>
  </form>
{:else}
  <div class="pad" bind:this={el}>
    <p
      class={['dots', { bad: error }]}
      role="status"
      aria-label={t('profile.login.pin_count', { n: pin.length })}
    >
      {#each Array(pin.length) as _, i (i)}<i></i>{/each}
    </p>
    <p class="err" role="alert">{error ?? ''}</p>
    <div class="keys" role="group" aria-label={t('profile.login.pin_title')}>
      {#each keys as k (k)}<button
          type="button"
          data-k={k}
          class={{ ok: k === 'ok' }}
          disabled={k === 'ok' && (pin.length < 4 || busy)}
          aria-label={k === 'del'
            ? t('profile.login.pin_clear')
            : k === 'ok'
              ? t('profile.login.pin_ok')
              : undefined}
          onclick={() => press(k)}
        >
          {#if k === 'del'}<Delete size="1.1em" />{:else if k === 'ok'}<ArrowRight
              size="1.1em"
            />{:else}{k}{/if}
        </button>{/each}
    </div>
  </div>
{/if}
<Button variant="ghost" onclick={swap}>
  {t(letters ? 'profile.login.pin_digits' : 'profile.login.pin_letters')}
</Button>

<style>
  form {
    display: grid;
    gap: 16px;
    width: min(calc(320px * var(--scale)), calc(100vw - 40px));
  }
  .pad {
    --k: calc(clamp(60px, 9.5dvh, 84px) * var(--scale));
    display: grid;
    justify-items: center;
  }
  .dots {
    display: flex;
    justify-content: center;
    flex-wrap: wrap;
    gap: 14px;
    min-height: 16px;
  }
  .dots i {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--ink);
  }
  .bad {
    animation: no 0.34s;
  }
  @keyframes no {
    25% {
      transform: translateX(-9px);
    }
    60% {
      transform: translateX(7px);
    }
  }
  .err {
    min-height: 1.5em;
    margin: 10px 0 8px;
    color: var(--bad);
    font-weight: 700;
    text-align: center;
    max-width: 26ch;
  }
  .keys {
    display: grid;
    grid-template-columns: repeat(3, var(--k));
    gap: calc(12px * var(--scale));
  }
  button {
    display: grid;
    place-items: center;
    height: var(--k);
    border-radius: 50%;
    background: var(--fill);
    font-size: calc(var(--k) * 0.38);
    font-weight: 700;
    transition:
      background 0.15s,
      transform 0.15s var(--ease);
  }
  button:hover {
    background: var(--fill-2);
  }
  button:active {
    transform: scale(0.94);
  }
  button:focus-visible {
    border-radius: 50%;
  }
  [data-k='del'] {
    background: none;
  }
  .ok {
    background: var(--accent);
    color: var(--on-accent);
  }
  .ok:hover {
    background: var(--accent);
  }
  .ok:disabled {
    background: var(--fill);
    color: var(--ink-3);
    cursor: default;
  }
  @media (min-width: 760px) and (max-height: 520px) {
    .pad {
      --k: 50px;
    }
    .keys {
      gap: 6px 14px;
    }
    .err {
      margin: 2px 0;
    }
    form {
      gap: 10px;
    }
  }
</style>
