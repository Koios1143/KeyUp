<!--
  The primary button shared by the song, single song and leaderboard pages, with consistent wording.
-->
<script lang="ts">
  import { ListPlus, MicVocal } from '@lucide/svelte';
  import { innerWidth } from 'svelte/reactivity/window';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { startsNow } from './start';
  type Props = { disabled?: boolean; onclick: () => void };
  const { disabled = false, onclick }: Props = $props();
  const now = $derived(startsNow(room.room, (innerWidth.current ?? 0) >= 760));
</script>

<Button variant="primary" {disabled} {onclick}>
  {#if now}<MicVocal size={20} />{t('songs.sing')}{:else}<ListPlus size={20} />{t('songs.add')}{/if}
</Button>
