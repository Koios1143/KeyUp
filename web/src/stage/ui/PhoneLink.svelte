<script lang="ts">
  import { Smartphone } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { lanUrl } from '@/pages/remote/address';
  import { qrPath } from '@/pages/room/qr';
  import type { Stage } from '../stage.svelte';

  /** 開唱前把手機接成麥克風：掃描就會打開手機上的麥克風頁。 */
  let { stage, label = false, onopen }: { stage: Stage; label?: boolean; onopen?: () => void } = $props();
  let open = $state(false);
  const base = $derived(lanUrl(session.info)), url = $derived(base && room.room ? `${base.replace(/\/$/, '')}/r/${room.room.code}?mic=1` : null), code = $derived(open && url ? qrPath(url) : null);
  const native = $derived(!!session.info?.native_audio), names = $derived(stage.phoneNames), allowed = $derived(session.info?.features.microphone !== false && session.info?.features.phone_remote !== false);
  const show = () => { open = true; onopen?.(); };
</script>

{#if session.info?.features.microphone !== false}{#if label}<Button variant="ghost" onclick={show}><Smartphone size={20} />{t('stage.phone.open')}</Button>{:else}<IconButton label={t('stage.phone.open')} onclick={show}><Smartphone /></IconButton>{/if}{/if}

<Sheet bind:open title={t('stage.phone.open')}>
  {#if code && allowed}
    <div class="scan"><svg viewBox="0 0 {code.size} {code.size}" shape-rendering="crispEdges" role="img" aria-label={url}><path d={code.d} /></svg>
      <ol><li>{t('stage.phone.step_scan')}</li><li>{t('stage.phone.step_cert')}</li><li>{t('stage.phone.step_on')}</li></ol></div>
    <p class={['state', { on: names.length }]} role="status">{names.length ? t('stage.phone.linked', { names: names.join('、') }) : t('stage.phone.none')}</p>
    <p class="dim">{t(native ? 'stage.phone.native' : 'stage.phone.about')}</p>
  {:else}
    <p>{t('stage.phone.off')}</p>
    {#if session.isOwner}<div class="go"><Button variant="primary" href="/settings/network">{t('stage.phone.settings')}</Button></div>{:else}<p class="dim">{t('stage.phone.ask_owner')}</p>{/if}
  {/if}
</Sheet>

<style>
  .scan { display: flex; flex-wrap: wrap; align-items: center; gap: 24px 32px; } svg { width: min(220px, 60vw); height: auto; background: #fff; border-radius: var(--radius); flex: none; } path { fill: #000; } ol { flex: 1; min-width: 220px; display: grid; gap: 12px; padding-left: 1.3em; list-style: decimal; } li::marker { font-weight: 900; }
  .state { margin-top: 22px; font-weight: 700; color: var(--ink-2); } .state.on { color: var(--good); } p + p { margin-top: 8px; } .go { margin-top: 18px; }
</style>
