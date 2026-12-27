<script lang="ts">
  import { ChevronDown } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { ICON } from './scene';
  /** 目前的使用情境，按下去可以更換。只有擁有者看得到。 */
  const now = $derived(session.isOwner ? session.info?.scenario : null),
    Icon = $derived(now ? ICON[now] : null);
</script>

{#if now && Icon}<Button
    href="/scene"
    aria-label={t('scene.open', { name: t(`scene.name.${now}`) })}
  >
    <Icon size={20} /><span class="nm">{t(`scene.name.${now}`)}</span><ChevronDown size={18} />
  </Button>{/if}
