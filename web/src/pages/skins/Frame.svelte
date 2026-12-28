<!--
  The preview frame. The skin's CSS stays inside it, so a broken skin does not affect this page.
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import type { Skin, SkinPart, UiPrefs } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { prefs } from '@/lib/state/prefs.svelte';
  import { read, send, type FromPreview } from './link';
  let { skin, off }: { skin: Skin | null; off: SkinPart[] } = $props();
  let el = $state<HTMLIFrameElement>(),
    ready = $state(0),
    height = $state(0);
  onMount(() => {
    const hear = (e: MessageEvent) => {
      const m = read<FromPreview>(e, el?.contentWindow);
      if (m?.ku === 'skin-ready') ready++;
      else if (m?.ku === 'skin-size') height = m.height;
    };
    addEventListener('message', hear);
    return () => removeEventListener('message', hear);
  });
  $effect(() => {
    if (ready)
      send(el?.contentWindow, {
        ku: 'skin-show',
        skin: $state.snapshot(skin) as Skin | null,
        off: [...off],
        ui: $state.snapshot(prefs.ui) as UiPrefs,
      });
  });
</script>

<!-- No menus, dialogs or new windows -->
<iframe
  bind:this={el}
  src="/skin-preview"
  title={t('skin.preview')}
  sandbox="allow-scripts allow-same-origin"
  tabindex="-1"
  style:height="{height || 560}px"
  class={{ ready: height > 0 }}
></iframe>

<style>
  iframe {
    display: block;
    width: 100%;
    border: 0;
    opacity: 0;
    transition: opacity 0.25s;
    color-scheme: dark;
  }
  .ready {
    opacity: 1;
  }
</style>
