<script lang="ts">
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Row from './Row.svelte';
  /** 只有在桌面程式裡才有。 */
  const desktop = (window as { karaDesktop?: { showOptions?: () => void } }).karaDesktop;
  const SOFT: [string, string, string][] = [['Svelte', 'MIT', 'https://svelte.dev'], ['Lucide', 'ISC', 'https://lucide.dev'], ['Noto Sans CJK', 'OFL-1.1', 'https://fonts.google.com/noto'], ['axum、tokio', 'MIT', 'https://github.com/tokio-rs'], ['ONNX Runtime', 'MIT', 'https://onnxruntime.ai'], ['PyTorch', 'BSD-3-Clause', 'https://pytorch.org']];
  const TOOLS: [string, string, string][] = [['yt-dlp', 'GPL-3.0+', 'https://github.com/yt-dlp/yt-dlp'], ['FFmpeg', 'LGPL-2.1+／GPL-2.0+', 'https://ffmpeg.org'], ['Deno', 'MIT', 'https://deno.com'], ['uv', 'Apache-2.0／MIT', 'https://github.com/astral-sh/uv']];
</script>

{#snippet list(items: [string, string, string][])}<ul>{#each items as [n, l, u] (n)}<li><a href={u} target="_blank" rel="noreferrer">{n}</a><span class="dim">{l}</span></li>{/each}</ul>{/snippet}
<Row id="version"><b class="num">{session.info?.version}</b></Row>
{#if desktop?.showOptions}<Row id="desktop"><Button onclick={() => desktop.showOptions?.()}>{t('settings.about.desktop_open')}</Button></Row>{/if}
<p class="dim note">{t('settings.about.notice')}</p>
<Row id="licenses" stack>
  <h4>{t('settings.about.software')}</h4>{@render list(SOFT)}
  <h4>{t('settings.about.tools')}</h4>{@render list(TOOLS)}
  <p class="dim all"><a class="u" href="/licenses.txt" target="_blank">{t('settings.about.all_licenses')}</a></p>
  {#if session.isOwner}<h4>{t('settings.about.models')}</h4><p class="dim">{t('settings.about.models_hint')}<a class="u" href="/settings/models?f=models">{t('settings.about.open_models')}</a></p>{/if}
</Row>

<style>
  .note { max-width: 60ch; padding: 6px 0 14px; } h4 { font-size: var(--t-sm); margin: 18px 0 2px; } li { display: flex; justify-content: space-between; gap: 20px; min-height: 40px; align-items: center; border-bottom: 1px solid var(--line); } li a { font-weight: 700; display: inline-flex; align-items: center; min-height: 44px; } a:hover, .u { text-decoration: underline; text-underline-offset: 3px; } .all .u { margin-left: 0; display: inline-flex; align-items: center; min-height: 44px; } .u { margin-left: 10px; color: var(--ink); font-weight: 700; }
</style>
