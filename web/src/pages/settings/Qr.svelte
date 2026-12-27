<script lang="ts">
  import { t } from '@/lib/i18n';
  import { qrPath } from '../room/qr';
  let { text, size = 200 }: { text: string; size?: number } = $props();
  const code = $derived.by(() => {
    try {
      return qrPath(text);
    } catch {
      return null;
    }
  });
</script>

{#if code}<svg
    viewBox="0 0 {code.size} {code.size}"
    width={size}
    height={size}
    role="img"
    aria-label="QR{t('common.sep.colon')}{text}"
    shape-rendering="crispEdges"
  >
    <rect width={code.size} height={code.size} fill="#fff" /><path d={code.d} fill="#000" />
  </svg>{:else}<p class="dim">{t('settings.net.qr_fail')}</p>{/if}

<style>
  svg {
    border-radius: var(--radius);
    flex: none;
  }
  p {
    font-size: var(--t-xs);
    max-width: 24ch;
  }
</style>
