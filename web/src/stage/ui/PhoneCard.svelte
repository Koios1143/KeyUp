<script lang="ts">
  import { t } from '@/lib/i18n';
  import { rtc } from '@/lib/rtc';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { lanUrl } from '@/pages/remote/address';
  import { isLoopback } from '@/pages/room/invite';
  import { qrPath } from '@/pages/room/qr';

  /**
   * QR code and steps for using a phone as a microphone. `early`: the stage is not open yet, so the
   * phone connects only when singing starts.
   */
  let { early = false }: { early?: boolean } = $props();
  const base = $derived(lanUrl(session.info)),
    url = $derived(
      base && room.room ? `${base.replace(/\/$/, '')}/r/${room.room.code}?mic=1` : null,
    ),
    code = $derived(url ? qrPath(url) : null);
  const native = $derived(!!session.info?.native_audio),
    allowed = $derived(session.phoneMic && session.info?.features.phone_remote !== false);
  /** Link to whichever setting is missing. */
  const missing = $derived.by(() => {
    const f = session.info?.features;
    return f?.microphone === false
      ? 'scenario?f=f_microphone'
      : f?.phone_mic === false
        ? 'scenario?f=f_phone_mic'
        : f?.phone_remote === false
          ? 'scenario?f=f_phone_remote'
          : `network?f=${session.info?.urls.some((u) => !isLoopback(new URL(u).hostname)) ? 'https' : 'lan'}`;
  });
  /** Phones already connected and acting as microphones. */
  const names = $derived(
    [
      ...new Set([
        ...rtc.phoneMics.map((x) => x.memberId),
        ...(room.room?.phone_mics ?? []).map((x) => x.member_id),
      ]),
    ].map(
      (id) => room.room?.members.find((m) => m.id === id)?.profile?.name ?? t('stage.phone.open'),
    ),
  );
</script>

{#if code && allowed}
  <div class="scan">
    <svg
      viewBox="0 0 {code.size} {code.size}"
      shape-rendering="crispEdges"
      role="img"
      aria-label={url}
    >
      <path d={code.d} />
    </svg>
    <ol>
      <li>{t('stage.phone.step_scan')}</li>
      <li>{t('stage.phone.step_cert')}</li>
      <li>{t('stage.phone.step_on')}</li>
    </ol>
  </div>
  <p class={['state', { on: names.length }]} role="status">
    {names.length
      ? t('stage.phone.linked', { names: names.join(t('common.sep.and')) })
      : t(early ? 'stage.phone.early' : 'stage.phone.none')}
  </p>
  <p class="dim">{t(native ? 'stage.phone.native' : 'stage.phone.about')}</p>
{:else}
  <p>{t('stage.phone.off')}</p>
  {#if session.isOwner}<div class="go">
      <Button variant="primary" href="/settings/{missing}">{t('common.settings')}</Button>
    </div>{:else}<p class="dim">{t('stage.phone.ask_owner')}</p>{/if}
{/if}

<style>
  .scan {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 24px 32px;
  }
  svg {
    width: min(220px, 60vw);
    height: auto;
    background: #fff;
    border-radius: var(--radius);
    flex: none;
  }
  path {
    fill: #000;
  }
  ol {
    flex: 1;
    min-width: 220px;
    display: grid;
    gap: 12px;
    padding-left: 1.3em;
    list-style: decimal;
  }
  li::marker {
    font-weight: 900;
  }
  .state {
    margin-top: 22px;
    font-weight: 700;
    color: var(--ink-2);
  }
  .state.on {
    color: var(--good);
  }
  p + p {
    margin-top: 8px;
  }
  .go {
    margin-top: 18px;
  }
</style>
