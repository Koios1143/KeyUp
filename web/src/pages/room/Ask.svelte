<script lang="ts">
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  /** Confirm before running an action that cannot be undone. */
  let {
    open = $bindable(false),
    title,
    hint,
    action,
    onyes,
  }: { open?: boolean; title: string; hint: string; action: string; onyes: () => void } = $props();
</script>

<Sheet bind:open {title} center>
  <p class="dim">{hint}</p>
  {#snippet footer()}<Button variant="ghost" onclick={() => (open = false)}>
      {t('common.cancel')}
    </Button><Button
      variant="danger"
      onclick={() => {
        open = false;
        onyes();
      }}
    >
      {action}
    </Button>{/snippet}
</Sheet>
