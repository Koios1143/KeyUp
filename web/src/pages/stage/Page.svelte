<script lang="ts">
  import { listen } from '@/app/queue/sound.svelte';
  import View from '@/stage/ui/View.svelte';
</script>

{#if !listen.moving}<View />{/if}
