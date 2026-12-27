<script lang="ts">
  import { ChevronRight } from '@lucide/svelte';
  import { onDestroy } from 'svelte';
  import { go, router } from '@/app/router.svelte';
  import { api, ApiFail, type Me, type SingerPrefs } from '@/lib/api';
  import type { VoiceFx } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { prefs } from '@/lib/state/prefs.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { PIN_MIN, pinOk } from '@/lib/ui/pin';
  import Slider from '@/lib/ui/Slider.svelte';
  import { stageBack } from '@/app/stage-back.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import { fullFx, presetFx } from '@/lib/ui/voice-fx/fx';
  import VoiceFxPanel from '@/lib/ui/voice-fx/VoiceFxPanel.svelte';

  /** Visible only to the user. Each item is saved as soon as it changes. */
  let { me, open = $bindable(false) }: { me: Me; open?: boolean } = $props();
  $effect(() => {
    if (open) {
      error = null;
      a = b = '';
    }
  });
  let a = $state(''),
    b = $state(''),
    error = $state<string | null>(null),
    busy = $state(false);
  const code = (e: unknown) => (e instanceof ApiFail ? e.code : 'internal');
  const put = (p: Partial<SingerPrefs>) => {
      if (session.me) Object.assign(session.me.singer, p);
    },
    change = (p: Partial<SingerPrefs>) => {
      put(p);
      void set(p);
    };
  async function set(p: Partial<SingerPrefs>) {
    try {
      await api.patchMe({ singer: p });
    } catch (e) {
      toast(t(`error.${code(e)}`), 'bad');
      await session.refresh().catch(() => {});
    }
  }
  async function setPin(pin: string | null) {
    busy = true;
    error = null;
    try {
      const x = await api.patchMe({ pin });
      if (session.me) {
        session.me.profile.has_pin = x.profile.has_pin;
        session.me.pin_weak = x.pin_weak;
      }
      toast(t(pin ? 'profile.singer.pin_saved' : 'profile.singer.pin_removed'));
      open = false;
      a = b = '';
    } catch (e) {
      error =
        code(e) === 'invalid_input' && !pin ? t('profile.singer.pin_owner') : t(`error.${code(e)}`);
    }
    busy = false;
  }
  // When arriving from a settings search result, scroll to that item and highlight it.
  $effect(() => {
    const id = router.query.get('f'),
      el = id && document.getElementById(id === 'all' ? 'prefs' : `p-${id}`);
    if (!el) return;
    const timer = setTimeout(() => {
      el.scrollIntoView({ block: id === 'all' ? 'start' : 'center' });
      if (id === 'all') return;
      el.classList.add('hit');
      el.querySelector<HTMLElement>('input, button')?.focus({ preventScroll: true });
    }, 80);
    return () => {
      clearTimeout(timer);
      el.classList.remove('hit');
    };
  });
  // A slider changes continuously while dragged: update the screen immediately and save once it
  // stops.
  let tuning = $state(false),
    wait: ReturnType<typeof setTimeout> | undefined,
    unsaved = false;
  function flush() {
    clearTimeout(wait);
    if (!unsaved) return;
    unsaved = false;
    void set({ fx: $state.snapshot(me.singer.fx) ?? null });
  }
  function setFx(fx: VoiceFx | null) {
    put({ fx });
    unsaved = true;
    clearTimeout(wait);
    wait = setTimeout(flush, 500);
  }
  onDestroy(flush);
  const fxName = $derived(
    !me.singer.fx
      ? ''
      : me.singer.fx.preset === 'custom'
        ? t('profile.singer.fx_custom')
        : t(`stage.fx.preset.${me.singer.fx.preset}`),
  );
  function submit(e: SubmitEvent) {
    e.preventDefault();
    if (!pinOk(a)) error = t('profile.login.pin_bad', { n: PIN_MIN });
    else if (a !== b) error = t('profile.singer.pin_differ');
    else void setPin(a);
  }
</script>

<div class="cols">
  <div>
    <div id="p-confirm_first">
      <Toggle
        label={t('profile.singer.confirm_first')}
        hint={t('profile.singer.confirm_first_hint')}
        checked={prefs.ui.confirm_first}
        onchange={(v) => {
          prefs.ui.confirm_first = v;
          prefs.save();
        }}
      />
    </div>
    <div id="p-stage_back">
      <Toggle
        label={t('profile.singer.stage_back')}
        hint={t('profile.singer.stage_back_hint')}
        checked={stageBack.on}
        onchange={(v) => stageBack.set(v)}
      />
    </div>
    <div class="g" id="p-stage_leave">
      <span class="cap">{t('profile.singer.stage_leave')}</span><Segmented
        label={t('profile.singer.stage_leave')}
        value={stageBack.leave}
        options={(['ask', 'pause', 'keep'] as const).map((v) => ({
          value: v,
          label: t(`profile.singer.stage_leaves.${v}`),
        }))}
        onchange={(v) => stageBack.setLeave(v)}
      /><small>{t('profile.singer.stage_leave_hint')}</small>
    </div>
    <div id="p-fill_in">
      <Toggle
        label={t('profile.singer.fill_in')}
        hint={t('profile.singer.fill_in_hint')}
        checked={me.singer.fill_in}
        onchange={(v) => change({ fill_in: v })}
      />
    </div>
    <div id="p-record">
      <Toggle
        label={t('profile.singer.record')}
        hint={t('profile.singer.record_hint')}
        checked={me.singer.save_recordings}
        disabled={session.info?.features.recording === false}
        onchange={(v) => change({ save_recordings: v })}
      />{#if session.info?.features.recording === false}<p class="why">
          {t(
            session.isOwner ? 'profile.singer.record_off_mine' : 'profile.singer.record_off',
          )}{#if session.isOwner}
            <a href="/settings/scenario?f=f_recording">{t('profile.singer.record_open')}</a>{/if}
        </p>{/if}
    </div>
    <div id="p-public">
      <Toggle
        label={t('profile.singer.public')}
        hint={t('profile.singer.public_hint')}
        checked={me.singer.public_scores}
        onchange={(v) => change({ public_scores: v })}
      />
    </div>
    <div id="p-fx">
      <Toggle
        label={t('profile.singer.fx')}
        hint={t('profile.singer.fx_hint')}
        checked={!!me.singer.fx}
        onchange={(on) => {
          setFx(on ? presetFx('karaoke') : null);
          flush();
        }}
      />
    </div>
    {#if me.singer.fx}<div class="line">
        <span><b>{t('profile.singer.fx_mine')}</b><small>{fxName}</small></span><Button
          onclick={() => (tuning = true)}
        >
          {t('profile.singer.fx_edit')}
        </Button>
      </div>{/if}
  </div>
  <div>
    <div class="g" id="p-guide">
      <Slider
        label={t('profile.singer.guide')}
        min={0}
        max={1}
        step={0.05}
        value={me.singer.guide_level}
        format={(v) => `${Math.round(v * 100)}%`}
        onchange={(v) => change({ guide_level: v })}
      /><small>{t('profile.singer.guide_hint')}</small>
    </div>
    {#if me.profile.role !== 'guest' || me.profile.pending}<div class="line" id="p-pin">
        <span>
          <b>{t('profile.singer.pin')}</b><small>
            {t(me.profile.has_pin ? 'profile.singer.pin_on' : 'profile.singer.pin_off')}
          </small>
        </span><Button
          onclick={() => {
            open = true;
            error = null;
            a = b = '';
          }}
        >
          {t(me.profile.has_pin ? 'profile.singer.pin_change' : 'profile.singer.pin_set')}
        </Button>
      </div>{/if}
    <a class="line" href="/settings/appearance">
      <span>
        <b>{t('profile.singer.appearance')}</b><small>{t('profile.singer.appearance_hint')}</small>
      </span><ChevronRight />
    </a>
    {#if session.isOwner}<a class="line" href="/settings">
        <span>
          <b>{t('common.settings')}</b><small>{t('profile.singer.host_hint')}</small>
        </span><ChevronRight />
      </a>{/if}
    <div class="out">
      <Button href="/login">{t('profile.singer.switch')}</Button><Button
        variant="ghost"
        onclick={async () => {
          if (await session.signOut()) go('/login', true);
          else toast(t('profile.singer.sign_out_failed'), 'bad');
        }}
      >
        {t('common.sign_out')}
      </Button>
    </div>
  </div>
</div>

<Sheet
  bind:open
  title={t(me.profile.has_pin ? 'profile.singer.pin_change' : 'profile.singer.pin_set')}
  center
>
  <form id="pin" onsubmit={submit}>
    <Field
      label={t('profile.singer.pin_new')}
      type="password"
      inputmode="numeric"
      autocomplete="new-password"
      maxlength={32}
      hint={t('settings.users.pin_hint', { n: PIN_MIN })}
      bind:value={a}
    /><Field
      label={t('profile.singer.pin_again')}
      type="password"
      inputmode="numeric"
      autocomplete="new-password"
      maxlength={32}
      bind:value={b}
      {error}
    />{#if me.profile.has_pin}<p class="dim">{t('profile.singer.pin_note')}</p>{/if}
  </form>
  {#snippet footer()}{#if me.profile.has_pin}<span class="rm">
        <Button variant="ghost" {busy} onclick={() => setPin(null)}>
          {t('profile.singer.pin_remove')}
        </Button>
      </span>{/if}<Button type="submit" form="pin" variant="primary" {busy}>
      {t('common.save')}
    </Button>{/snippet}
</Sheet>

<Sheet bind:open={tuning} title={t('profile.singer.fx_title')}>
  {#if me.singer.fx}<VoiceFxPanel value={fullFx(me.singer.fx)} onchange={setFx} />{/if}
  <p class="dim fxw">{t('profile.singer.fx_where')}</p>
</Sheet>

<style>
  .why {
    font-size: var(--t-xs);
    color: var(--warn);
    margin: -6px 0 10px;
  }
  .why a {
    display: inline-block;
    padding: 12px 0;
    margin: -12px 0;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  :global(.hit) {
    animation: hit 1.8s var(--ease);
    border-radius: 12px;
  }
  @keyframes hit {
    0%,
    40% {
      background: var(--fill-2);
      box-shadow: 0 0 0 10px var(--fill-2);
    }
  }
  .cols {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px clamp(32px, 6vw, 96px);
  }
  .fxw {
    margin-top: 18px;
    font-size: var(--t-sm);
  }
  small {
    display: block;
    font-size: var(--t-xs);
    color: var(--ink-2);
    font-weight: 500;
  }
  .g {
    padding: 12px 0 14px;
  }
  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
    padding: 12px 0;
    min-height: 68px;
  }
  b {
    font-weight: 700;
  }
  .out {
    display: flex;
    gap: 10px;
    margin-top: 14px;
  }
  form {
    display: grid;
    gap: 18px;
  }
  .rm {
    margin-right: auto;
  }
  @media (max-width: 759px) {
    .cols {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
