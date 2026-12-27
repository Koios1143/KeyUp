<script lang="ts">
  import { tick } from 'svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import { hint, label, type ItemId } from './sections';
  let {
    id,
    checked,
    disabled = false,
    onchange,
  }: {
    id: ItemId;
    checked: boolean;
    disabled?: boolean;
    onchange: (v: boolean) => void;
  } = $props();
  let shown = $derived(checked);
  /** 上層還沒接受新的值（例如先詢問）時，開關跟著 `checked`。 */
  async function flip(v: boolean) {
    onchange(v);
    await tick();
    shown = checked;
  }
</script>

<div class="row" id="s-{id}">
  <Toggle bind:checked={shown} {disabled} label={label(id)} hint={hint(id)} onchange={flip} />
</div>
