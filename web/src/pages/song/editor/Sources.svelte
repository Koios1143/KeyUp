<script lang="ts">
  import { ChevronDown, FileUp } from '@lucide/svelte';
  import { onMount } from 'svelte';
  import type { LyricCandidate } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import { LYRICS_MAX, lyricsTooBig } from '@/lib/ui/lyrics';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import type { Editor } from './store.svelte';
  import { matchWords, sniff } from './words';

  /** 改用其他歌詞，或貼上自己的。套用後由伺服器重新對時。 */
  let { ed }: { ed: Editor } = $props();
  let open = $state<string | null>(null), text = $state(''), file = $state<HTMLInputElement>(), ask = $state(false), chosen = $state.raw<LyricCandidate | null>(null), tooBig = $state(false), sending = $state(false);
  const key = (c: LyricCandidate) => `${c.origin}:${c.external_id}`, kind = $derived(sniff(text)), gap = (c: LyricCandidate) => (c.duration_ms ? (c.duration_ms - ed.duration) / 1000 : 0);
  onMount(() => { if (!ed.candidates) void ed.loadCandidates(); });
  async function read(f?: File) { tooBig = false; if (!f) return; if (f.size > LYRICS_MAX) { tooBig = true; return; } const b = await f.arrayBuffer(); text = new TextDecoder('utf-8').decode(b); if (text.includes('\uFFFD')) for (const e of ['utf-16le', 'big5', 'gb18030', 'shift_jis']) { try { text = new TextDecoder(e, { fatal: true }).decode(b); break; } catch { /* 試下一種編碼 */ } } }
  function confirm(c: LyricCandidate | null) { chosen = c; ask = true; }
  async function apply() { sending = true; const ok = await ed.applyLyrics(chosen ? { origin: chosen.origin, external_id: chosen.external_id } : { text }); sending = false; if (ok) { ask = false; if (ok === 'clash') return; if (!chosen) text = ''; document.querySelector('.scroll')?.scrollTo({ top: 0 }); } }
</script>

{#if ed.job}
  <div class="job" role="status"><b>{t(ed.job.state === 'downloading_model' ? 'import.model_dl' : ed.job.state === 'failed' ? (ed.simple ? 'editor.source.failed_simple' : 'editor.source.failed') : ed.job.state === 'waiting_for_gpu' ? 'editor.source.gpu' : ed.simple ? 'editor.source.working_simple' : 'editor.source.working')}</b>
    {#if ed.job.state === 'failed'}<p class="dim">{t(`error.${ed.job.error?.code ?? 'internal'}`)}</p><Button onclick={() => (ed.job = null)}>{t('common.close')}</Button>{:else}<i style:--p={ed.job.progress}></i><p class="dim">{t('editor.source.keep')}</p>{/if}</div>
{/if}
<h2>{t('editor.source.found')}</h2>
{#if !ed.candidates}<p class="dim">{t('common.loading')}</p>
{:else if !ed.candidates.length}<p class="dim">{t('editor.source.none')}</p>
{:else}
  <ul>{#each ed.candidates as c (key(c))}{const on = $derived(open === key(c))}
    <li><button class="row" aria-expanded={on} onclick={() => (open = on ? null : key(c))}><span><b class="cut">{c.title}</b><small class="cut">{c.artist}</small><small>{[t(`editor.origin.${c.origin}`), t(c.has_word_sync ? 'editor.sync.word' : c.has_line_sync ? 'editor.sync.line' : 'editor.sync.none'), Math.abs(gap(c)) >= 2 ? t(gap(c) > 0 ? 'editor.source.longer' : 'editor.source.shorter', { n: Math.round(Math.abs(gap(c))) }) : ''].filter(Boolean).join('，')}</small></span><span class={["m", matchWords(c.match_score)]}>{t(`editor.match.${matchWords(c.match_score)}`)}{#if c.match_score != null}<small class="num">{Math.round(c.match_score * 100)}%</small>{/if}</span><ChevronDown size={20} style={on ? 'rotate: 180deg' : ''} /></button>
      {#if on}<pre>{c.preview}</pre><Button disabled={!!ed.job && ed.job.state !== 'failed'} onclick={() => confirm(c)}>{t('editor.source.use')}</Button>{/if}</li>{/each}</ul>
{/if}
<h2 class="second"><label for="paste">{t('editor.source.paste')}</label></h2>
<p class="dim">{t('editor.source.paste_hint')}</p>
<textarea id="paste" bind:value={text} rows="7" spellcheck="false" placeholder="[00:12.30]" ondragover={(e) => e.preventDefault()} ondrop={(e) => { const f = e.dataTransfer?.files[0]; if (f) { e.preventDefault(); void read(f); } }}></textarea>
{#if tooBig || lyricsTooBig(text)}<p class="bad" role="alert">{t('editor.source.too_big')}</p>{:else if text.trim()}<p class="dim">{t('editor.source.format', { name: t(`editor.format.${kind}`) })}</p>{/if}
<div class="act"><Button disabled={!text.trim() || lyricsTooBig(text) || (!!ed.job && ed.job.state !== 'failed')} onclick={() => confirm(null)}>{t('editor.source.use_text')}</Button><Button variant="ghost" onclick={() => file?.click()}><FileUp size={20} />{t('editor.source.file')}</Button><input bind:this={file} class="sr" type="file" tabindex="-1" aria-hidden="true" accept=".lrc,.elrc,.txt,.ttml,.xml,.ass,.ssa,.srt,.yrc,.qrc,.krc" onchange={(e) => { void read(e.currentTarget.files?.[0]); e.currentTarget.value = ''; }} /></div>

<Sheet bind:open={ask} title={t('editor.source.confirm')} center>
  <p>{t(ed.simple ? 'editor.source.confirm_simple' : 'editor.source.confirm_text')}</p>{#if ed.dirty}<p class="warn">{t('editor.source.confirm_dirty')}</p>{/if}
  {#snippet footer()}<Button variant="ghost" onclick={() => (ask = false)}>{t('common.cancel')}</Button><Button variant="primary" busy={sending} onclick={apply}>{t(ed.simple ? 'editor.source.confirm' : 'editor.source.confirm_do')}</Button>{/snippet}
</Sheet>

<style>
  h2 { font-size: var(--t); margin-top: 6px; } .second { margin-top: 34px; } p { font-size: var(--t-sm); margin-top: 6px; } li { border-top: 1px solid var(--line); padding: 2px 0; } li:first-child { border: 0; } ul { margin-top: 6px; }
  .row { display: grid; grid-template-columns: minmax(0, 1fr) auto auto; align-items: center; gap: 12px; width: 100%; padding: 10px 0; text-align: left; } .row b, .row small { display: block; } small { font-size: var(--t-xs); color: var(--ink-2); font-weight: 500; } .m { text-align: right; font-weight: 700; } .good { color: var(--good); } .low { color: var(--warn); } .unknown { color: var(--ink-3); }
  pre { font: inherit; font-size: var(--t-sm); white-space: pre-wrap; max-height: 260px; overflow: auto; margin: 0 0 12px; padding: 10px 14px; border-radius: 12px; background: var(--fill); } li :global(.b) { margin-bottom: 14px; }
  textarea { width: 100%; margin-top: 10px; padding: 12px 14px; border: 1px solid var(--line); border-radius: 12px; background: var(--fill); resize: vertical; line-height: 1.5; } textarea:focus { outline: 0; border-color: rgb(255 255 255 / .6); } textarea::placeholder { color: var(--ink-3); } .act { display: flex; flex-wrap: wrap; gap: 8px; margin: 12px 0 28px; } .bad { color: var(--bad); } .warn { color: var(--warn); }
  .job { padding: 4px 0 18px; margin-bottom: 18px; border-bottom: 1px solid var(--line); display: grid; gap: 8px; justify-items: start; } .job i { width: 100%; height: 4px; border-radius: 2px; background: linear-gradient(90deg, var(--ink) calc(var(--p) * 100%), var(--fill-3) 0); }
</style>
