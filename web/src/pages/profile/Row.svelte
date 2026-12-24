<script lang="ts">
  import { Trash2 } from '@lucide/svelte';
  import type { Performance } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import Cover from '@/lib/ui/Cover.svelte';
  import { ago, keyText } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Rank from '@/lib/ui/Rank.svelte';
  import { songOf } from './songs.svelte';
  /** `ondelete`：可以刪除這筆時才有。 */
  let { p, ondelete }: { p: Performance; ondelete?: () => void } = $props();
  const song = $derived(songOf(p.song_id));
</script>

<li><a href="/results/{p.id}">{#if song}<Cover {song} size={52} />{:else}<span class="none" aria-hidden="true">{[...p.song_title][0]}</span>{/if}
  <span class="t"><b class="cut">{p.song_title}</b><small class="cut">{p.song_artist}</small></span>
  <span class="s num">{#if p.score}<span><Rank rank={p.score.rank} size={18} /><b>{p.score.total.toFixed(2)}</b></span>{:else}<span class="dim">{t('profile.page.no_score')}</span>{/if}<small>{ago(p.sung_at)}{p.key ? `　Key ${keyText(p.key)}` : ''}</small></span></a>{#if ondelete}<IconButton label="{t('profile.result.remove')}：{p.song_title}" onclick={ondelete}><Trash2 size={18} /></IconButton>{/if}</li>

<style>
  li { display: flex; align-items: center; gap: 4px; } a { flex: 1; min-width: 0; display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; gap: 14px; padding: 8px 10px; margin: 0 0 0 -10px; border-radius: 10px; transition: background .15s; } a:hover { background: var(--fill); }
  .none { display: grid; place-items: center; width: 52px; height: 52px; border-radius: var(--radius); background: var(--fill-2); font-weight: 900; font-size: 20px; color: var(--ink-3); }
  .t b, small { display: block; } .t b { font-weight: 700; } small { font-size: var(--t-xs); color: var(--ink-2); } .s { text-align: right; } .s > span { display: flex; justify-content: flex-end; align-items: center; gap: 8px; } .s b { font-weight: 700; }
</style>
