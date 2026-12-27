<script module lang="ts">
  import { SvelteSet } from 'svelte/reactivity';
  /** 這次已經回報過的歌；選單重新開啟後仍然記得。 */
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
  /** 「歌詞不對」。打開選歌詞的面板；`mark` 只回報，歌曲列在「待檢查」。 */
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

{#if session.me && !session.isPending}{#if mark}<!-- 不用 disabled，舞台上的方向鍵才不會失去位置 --><Button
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
