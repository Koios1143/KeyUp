<script lang="ts">
  import { api } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import { PIN_MIN, pinOk } from '@/lib/ui/pin';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { errorText } from './store.svelte';
  /** Set your own PIN, or set someone else's through `save`. Calls `ondone` on success. */
  let {
    open = $bindable(false),
    title,
    hint,
    save: other,
    ondone,
  }: {
    open?: boolean;
    title: string;
    hint?: string;
    save?: (pin: string) => Promise<void>;
    ondone?: () => void;
  } = $props();
  let pin = $state(''),
    again = $state(''),
    error = $state<string | null>(null),
    busy = $state(false);
  $effect(() => {
    if (open) {
      pin = again = '';
      error = null;
    }
  });
  async function save() {
    if (!pinOk(pin)) {
      error = t('profile.login.pin_bad', { n: PIN_MIN });
      return;
    }
    if (pin !== again) {
      error = t('settings.users.pin_differ');
      return;
    }
    busy = true;
    error = null;
    try {
      if (other) await other(pin);
      else {
        await api.patchMe({ pin });
        await session.refresh();
        toast(t('settings.users.pin_saved'));
      }
      open = false;
      ondone?.();
    } catch (e) {
      error = errorText(e);
    }
    busy = false;
  }
</script>

<Sheet bind:open {title} center>
  <form
    id="pin"
    onsubmit={(e) => {
      e.preventDefault();
      save();
    }}
  >
    {#if hint}<p class="dim">{hint}</p>{/if}<Field
      label={t('settings.users.pin_new')}
      type="password"
      inputmode="numeric"
      autocomplete="new-password"
      maxlength={32}
      hint={t('settings.users.pin_hint', { n: PIN_MIN })}
      bind:value={pin}
    /><Field
      label={t('settings.users.pin_again')}
      type="password"
      inputmode="numeric"
      autocomplete="new-password"
      maxlength={32}
      {error}
      bind:value={again}
    />
  </form>
  {#snippet footer()}<Button variant="ghost" onclick={() => (open = false)}>
      {t('common.cancel')}
    </Button><Button variant="primary" {busy} type="submit" form="pin">
      {t('common.save')}
    </Button>{/snippet}
</Sheet>

<style>
  form {
    display: grid;
    gap: 18px;
  }
</style>
