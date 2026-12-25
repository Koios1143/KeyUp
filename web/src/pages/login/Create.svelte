<script lang="ts">
  import { ChevronDown } from '@lucide/svelte';
  import { api, ApiFail, type Profile } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { CARD_COLORS } from '@/lib/ui/card/color';
  import ColorPick from '@/lib/ui/card/ColorPick.svelte';
  import CropSheet from '@/lib/ui/card/CropSheet.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import { PIN_MIN, pinOk } from '@/lib/ui/pin';
  import ProfileCard from '@/lib/ui/ProfileCard.svelte';

  /** 建立帳號，或把目前的訪客轉為帳號（`convert`）。 */
  let { convert = false, taken, onback, ondone }: { convert?: boolean; taken: number; onback: () => void; ondone: () => void } = $props();
  const guest = $derived(convert ? session.me?.profile : null);
  // svelte-ignore state_referenced_locally
  let name = $state(guest?.name ?? ''), color = $state(guest?.card.color ?? CARD_COLORS[taken % CARD_COLORS.length]), pin = $state(''), more = $state(false), busy = $state(false);
  let error = $state<{ name?: string; pin?: string; all?: string }>({}), file = $state<File | null>(null), avatar = $state.raw<Blob | null>(null), url = $state<string | null>(null), picker = $state<HTMLInputElement>();
  $effect(() => { if (!avatar) { url = guest?.avatar ?? null; return; } const u = URL.createObjectURL(avatar); url = u; return () => URL.revokeObjectURL(u); });
  const preview = $derived<Profile>({ id: guest?.id ?? 'new', name: name.trim() || t('profile.login.name'), role: 'member', bio: '', avatar: url, card: { layout: 'banner', color, pattern: guest?.card.pattern ?? 'plain', badges: guest?.card.badges ?? [] }, has_pin: false, pending: false, level: guest?.level ?? 1, created_at: 0 });

  async function submit(e: SubmitEvent) {
    e.preventDefault(); error = {}; const n = name.trim();
    if (!n) return void (error = { name: t('profile.login.name_need') }); if (pin && !pinOk(pin)) return void (error = { pin: t('profile.login.pin_bad', { n: PIN_MIN }) });
    busy = true;
    try { session.signIn(await api.createProfile({ name: n, ...(pin ? { pin } : {}) })); }
    catch (x) { const c = x instanceof ApiFail ? x.code : 'internal'; error = c === 'conflict' ? { name: t('profile.login.name_taken') } : { all: c === 'forbidden' ? t('profile.login.outside') : c === 'feature_disabled' ? t('profile.login.disabled') : t(`error.${c}`) }; busy = false; return; }
    // 帳號已建立；顏色與頭像失敗不影響登入。
    try { await api.patchMe({ profile: { card: { color } } }); if (avatar) await api.putAvatar(avatar); await session.refresh(); } catch { toast(t('profile.login.part_failed'), 'bad'); }
    if (session.isPending) toast(t('profile.pending.created'));
    ondone();
  }
</script>

<form onsubmit={submit}>
  <div class="card"><ProfileCard profile={preview} size="lg" /></div>
  <div class="f">
    <h1>{t(convert ? 'profile.login.convert_title' : 'profile.login.create')}</h1>
    {#if convert}<p class="dim">{t('profile.login.convert_hint')}</p>{/if}
    <!-- svelte-ignore a11y_autofocus -->
    <Field label={t('profile.login.name')} bind:value={name} maxlength={24} autocomplete="off" spellcheck={false} autofocus error={error.name} />
    <fieldset><legend>{t('profile.login.color')}</legend><ColorPick bind:value={color} /></fieldset>
    <details bind:open={more}><summary>{t('profile.login.optional')}<ChevronDown size={20} /></summary>
      <div class="opt"><Field label={t('profile.login.pin')} bind:value={pin} type="password" inputmode="numeric" pattern="[0-9]*" maxlength={32} autocomplete="new-password" hint={t('profile.login.pin_hint', { n: PIN_MIN })} error={error.pin} />
        <div class="av"><Button onclick={() => picker?.click()}>{t(avatar ? 'profile.login.avatar_change' : 'profile.login.avatar')}</Button>{#if avatar}<Button variant="ghost" onclick={() => (avatar = null)}>{t('profile.login.avatar_remove')}</Button>{/if}</div></div>
    </details>
    {#if error.all}<p class="bad" role="alert">{error.all}</p>{/if}
    <div class="act"><Button type="submit" variant="primary" {busy}>{t(convert ? 'profile.login.convert_submit' : 'profile.login.submit')}</Button><Button variant="ghost" onclick={onback}>{t('common.cancel')}</Button></div>
  </div>
</form>
<input bind:this={picker} hidden type="file" accept="image/*" onchange={(e) => { file = e.currentTarget.files?.[0] ?? null; e.currentTarget.value = ''; }} />
<CropSheet bind:file width={512} height={512} round onsave={async (b) => { avatar = b; }} />

<style>
  form { display: grid; grid-template-columns: minmax(0, 1.2fr) minmax(300px, calc(440px * var(--scale))); align-items: center; gap: clamp(32px, 6vw, 120px); } .card { display: grid; justify-items: end; }
  .f { display: grid; gap: 22px; } fieldset { border: 0; margin: 0; padding: 0; } legend { padding: 0; font-weight: 700; margin-bottom: 8px; }
  summary { display: flex; align-items: center; gap: 6px; min-height: var(--ctl); font-weight: 700; color: var(--ink-2); cursor: pointer; list-style: none; } summary::-webkit-details-marker { display: none; } summary:hover { color: var(--ink); } summary :global(svg) { transition: transform .2s var(--ease); } [open] summary :global(svg) { transform: rotate(180deg); }
  .opt { display: grid; gap: 18px; padding-top: 10px; } .av, .act { display: flex; gap: 10px; } .bad { color: var(--bad); }
  @media (max-width: 899px) { form { grid-template-columns: minmax(0, 1fr); gap: 24px; } .card { justify-items: stretch; } .card :global(.card) { --w: 100%; } }
</style>
