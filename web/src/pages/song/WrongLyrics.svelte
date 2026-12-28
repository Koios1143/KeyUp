<script module lang="ts">
  import { SvelteSet } from 'svelte/reactivity';
  /** Songs already reported this time; remembered after the menu is reopened. */
  const sent = new SvelteSet<string>();
</script>

<script lang="ts">
  import { FileQuestionMark } from '@lucide/svelte';
  import { picker, type Pickable } from '@/app/lyrics/picker.svelte';
  import { songFix } from '@/lib/api';
  import { errorText } from '@/lib/api/error';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  /**
   * "Wrong lyrics". Opens the lyric picker; `mark` only reports, listing the song under "Needs
   * checking".
   */
  let {
    song,
    variant = 'ghost',
    mark = false,
    onpick,
  }: { song: Pickable; variant?: 'ghost' | 'soft'; mark?: boolean; onpick?: () => void } = $props();
  let busy = false;
  const listed = $derived(sent.has(song.id) || song.quality.needs_review);
  async function report() {
    if (busy || listed) return;
    busy = true;
    const { id, title } = song;
    try {
      await songFix.report(id);
      sent.add(id);
      toast(
        session.isGuest ? t('editor.wrong.reported', { title }) : t('editor.wrong.reported_where'),
      );
      onpick?.();
    } catch (e) {
      toast(errorText(e), 'bad');
    }
    busy = false;
  }
</script>

{#if session.me && !session.isPending}{#if mark}<!-- Not disabled, so the arrow keys on the stage do not lose their position --><Button
      {variant}
      aria-disabled={listed || undefined}
      onclick={report}
    >
      <FileQuestionMark size={20} />{t(listed ? 'editor.wrong.listed' : 'editor.wrong.report')}
    </Button>
  {:else}<Button
      {variant}
      onclick={() => {
        onpick?.();
        picker.open(song);
      }}
    >
      <FileQuestionMark size={20} />{t(
        song.readiness.lyrics ? 'editor.wrong.title' : 'editor.wrong.add',
      )}
    </Button>{/if}{/if}
