<script lang="ts">
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { inviteUrl } from '@/pages/room/invite';
  import { qrPath } from '@/pages/room/qr';
  let { size = 'clamp(170px, 26vmin, 460px)' }: { size?: string } = $props();
  const link = $derived(room.room ? inviteUrl(room.room, session.info, location) : null),
    code = $derived(link && !link.onlyHere ? qrPath(link.url) : null);
</script>

{#if room.room && link}
  <figure>
    {#if code}<svg
        viewBox="0 0 {code.size} {code.size}"
        shape-rendering="crispEdges"
        role="img"
        aria-label={link.url}
        style:width={size}
      >
        <path d={code.d} />
      </svg>{/if}
    <figcaption>
      {#if link.onlyHere}<p class="dim">{t('stage.idle.only_here')}</p>{:else}<b>
          {t('stage.idle.scan')}
        </b><span class="dim">
          {link.url.replace(/^https?:\/\//, '').replace(/\/r\/.*/, '')}
        </span><span class="num code">{t('stage.idle.code', { code: room.room.code })}</span>{/if}
    </figcaption>
  </figure>
{/if}

<style>
  figure {
    display: grid;
    gap: 14px;
    justify-items: center;
    text-align: center;
  }
  svg {
    background: #fff;
    border-radius: var(--radius);
    height: auto;
  }
  path {
    fill: #000;
  }
  figcaption {
    display: grid;
    gap: 2px;
  }
  b {
    font-size: var(--t-lg);
  }
  .code {
    font-size: var(--t-lg);
    font-weight: 700;
  }
  p {
    max-width: 26ch;
  }
</style>
