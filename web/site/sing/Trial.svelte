<script lang="ts">
  import { untrack } from 'svelte';
  import { prefs } from '@/lib/state/prefs.svelte';
  import { skin } from '@/lib/state/skin.svelte';
  import Toasts from '@/lib/ui/Toasts.svelte';
  import View from '@/stage/ui/View.svelte';

  prefs.shown = () => skin.look;
  $effect.pre(() => {
    const ui = skin.look;
    void JSON.stringify(ui.theme);
    untrack(() => prefs.apply(ui));
  });
</script>

<View />
<Toasts />
