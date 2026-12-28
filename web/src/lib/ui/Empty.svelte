<script lang="ts">
  import type { Snippet } from 'svelte';
  let { title, hint, children }: { title: string; hint?: string; children?: Snippet } = $props();
</script>

<div>
  <h2>{title}</h2>
  {#if hint}<p class="dim">{hint}</p>{/if}{#if children}<div class="act">
      {@render children()}
    </div>{/if}
</div>

<style>
  div {
    display: grid;
    gap: 8px;
    place-content: center;
    justify-items: center;
    text-align: center;
    min-height: 50vh;
    padding: 24px;
  }
  .act {
    min-height: 0;
    padding: 12px 0 0;
    display: flex;
    gap: 10px;
  }
  p {
    max-width: 44ch;
    text-wrap: balance;
  }
</style>
