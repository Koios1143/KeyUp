<script lang="ts">
  import { go } from '@/app/router.svelte';
  import { api, ApiFail, type RoomMode } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';

  let name = $state(session.me ? t('room.create_default', { name: session.me.profile.name }) : ''),
    mode = $state<Exclude<RoomMode, 'local'>>('together'),
    more = $state(false),
    busy = $state(false);
  async function create() {
    busy = true;
    try {
      const r = await api.createRoom(name.trim(), mode);
      room.enter(r.code, { kind: 'remote' });
      if (import.meta.env.MODE === 'mock') {
        room.room = r;
        room.memberId = r.host ?? null;
      }
      if (mode === 'together') go('/stage');
      else scrollTo(0, 0);
    } catch (e) {
      toast(t(`error.${e instanceof ApiFail ? e.code : 'internal'}`), 'bad');
    }
    busy = false;
  }
</script>

<h2>{t('room.create')}</h2>
{#if session.isPending}<p class="dim">{t('error.approval_pending')}</p>
{:else if !session.me || session.isGuest}<p class="dim">{t('room.create_need_account')}</p>
  <div class="act"><Button href="/login?next=/room">{t('common.sign_in')}</Button></div>
{:else}
  <p class="dim">{t('room.create_hint')}</p>
  <form
    onsubmit={(e) => {
      e.preventDefault();
      if (name.trim() && !busy) void create();
    }}
  >
    <Field bind:value={name} label={t('room.create_name')} maxlength={40} />
    {#if more}<Segmented
        bind:value={mode}
        label={t('room.mode')}
        options={(['together', 'turns', 'split', 'chain'] as const).map((m) => ({
          value: m,
          label: t(`room.modes.${m}`),
        }))}
      />{/if}
    <p class="dim">
      {t(`room.mode_hint.${mode}`)}{#if !more}{' '}<button
          type="button"
          class="more"
          onclick={() => (more = true)}
        >
          {t('room.modes_more')}
        </button>{/if}
    </p>
    <Button type="submit" variant="primary" {busy} disabled={!name.trim()}>
      {t('room.create_go')}
    </Button>
  </form>
{/if}

<style>
  form {
    display: grid;
    gap: 16px;
    justify-items: start;
    max-width: 440px;
    margin-top: 16px;
  }
  form > :global(div:first-child) {
    width: 100%;
  }
  form p {
    font-size: var(--t-sm);
    min-height: 3em;
  }
  .more {
    font-weight: 700;
    color: var(--ink);
    text-decoration: underline;
    text-underline-offset: 4px;
    min-height: 32px;
  }
  .act {
    margin-top: 14px;
  }
</style>
