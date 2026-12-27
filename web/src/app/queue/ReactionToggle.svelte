<!-- 演唱的人可以不要別人的反應。房主整個關閉時不顯示。 -->
<script lang="ts">
  import type { QueueItem } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import { reactionLevel } from '@/pages/remote/permissions';
  import { queue } from './state.svelte';

  let { item }: { item: QueueItem } = $props();
</script>

{#if reactionLevel(room.room) !== 'off'}
  <Toggle
    label={t('queue.reactions.label')}
    hint={t('queue.reactions.hint')}
    checked={item.reactions !== false}
    disabled={!!queue.can.edit(item)}
    onchange={(reactions) =>
      room.send({
        type: 'update_item',
        item_id: item.id,
        key: null,
        rate: null,
        scoring: null,
        singers: null,
        reactions,
      })}
  />
{/if}
