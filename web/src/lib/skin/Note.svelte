<!--
  In appearance settings, says which items are currently decided by the skin and lets you switch
  back to your own.
-->
<script lang="ts">
  import type { SkinPart } from '@/lib/api/types';
  import { lang, t } from '@/lib/i18n';
  import { skin } from '@/lib/state/skin.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  let { parts }: { parts: SkinPart[] } = $props();
  const ruled = $derived(parts.filter((p) => skin.rules(p)));
</script>

{#if skin.current && ruled.length}<div>
    <p>
      {t('skin.note', {
        name: skin.current.name,
        parts: new Intl.ListFormat(lang(), { type: 'conjunction' }).format(
          ruled.map((p) => t(`skin.parts.${p}`)),
        ),
      })}
    </p>
    <Button
      onclick={() => {
        skin.useOwn(ruled);
        toast(t('skin.using_own'));
      }}
    >
      {t('skin.use_own')}
    </Button>
  </div>{/if}

<style>
  div {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px 20px;
    padding: 12px 0 16px;
    margin-bottom: 12px;
    border-bottom: 1px solid var(--line);
  }
  p {
    flex: 1 1 24ch;
    font-size: var(--t-sm);
    color: var(--ink-2);
    text-wrap: pretty;
  }
</style>
