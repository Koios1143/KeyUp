<script lang="ts">
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  let {
    open = $bindable(false),
    title,
    hint,
    action,
    cancel,
    onyes,
  }: {
    open?: boolean;
    title: string;
    hint: string;
    action: string;
    cancel?: string;
    onyes: () => void;
  } = $props();
</script>

<Sheet bind:open {title} center>
  <p class="dim">{hint}</p>
  {#snippet footer()}<Button variant="ghost" onclick={() => (open = false)}>
      {cancel ?? t('common.cancel')}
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
