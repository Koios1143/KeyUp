<script lang="ts">
  import { onMount } from 'svelte';
  import { ApiFail, compute, type ComputePlaylist, type ComputeStatus, type ComputeSync } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import { bytes } from '@/lib/ui/format';
  import { eta } from '../import/parse';
  import Confirm from './Confirm.svelte';
  import { hostUrl } from './hostUrl';
  import { models } from './modelStore.svelte';
  import Row from './Row.svelte';
  import { errorText, store } from './store.svelte';
  import Switch from './Switch.svelte';
  /** 由另一台電腦處理：配對、狀態、出門前下載。換網址必須中斷後重新配對。 */
  const host = $derived(store.s!.models.compute_host ?? null);
  let url = $state(''), code = $state(''), urlError = $state<string | null>(null), codeError = $state<string | null>(null), busy = $state(false), ask = $state(false);
  let st = $state.raw<ComputeStatus | null>(null), stError = $state<string | null>(null), testing = $state(false);
  let lists = $state.raw<ComputePlaylist[] | null>(null), listError = $state<string | null>(null), sync = $state.raw<ComputeSync | null>(null), picked = $state.raw<Set<string>>(new Set()), starting = $state(false);
  const active = $derived(sync?.state === 'running' || sync?.state === 'waiting'), chosen = $derived((lists ?? []).filter((l) => picked.has(l.id) && l.missing)), size = $derived(chosen.reduce((n, l) => n + l.missing_bytes, 0)), songs = $derived(chosen.reduce((n, l) => n + l.missing, 0)), free = $derived((models.hw?.disk_free_gb ?? Infinity) * 1024 ** 3);
  const left = $derived.by(() => { if (!sync?.eta_ms) return ''; const e = eta(sync.eta_ms); return t('import.eta', { t: t(`import.eta_${e.unit}`, { n: e.n }) }); });

  async function pair() {
    const u = hostUrl(url); urlError = 'error' in u ? t(`settings.compute.url_${u.error}`) : null; codeError = /^\d{6}$/.test(code.trim()) ? null : t('settings.compute.code_bad'); if ('error' in u || codeError || busy) return; busy = true;
    try { st = await compute.pair(u.url, code.trim()); stError = null; url = ''; code = ''; await store.load(); toast(t('settings.compute.paired', { name: st.name })); loadLists(); }
    catch (e) { const c = e instanceof ApiFail ? e.code : 'internal'; if (c === 'forbidden' || c === 'unauthorized') codeError = t('settings.compute.code_wrong'); else if (c === 'offline') urlError = t('settings.compute.unreachable'); else urlError = errorText(e); }
    busy = false;
  }
  async function check() { if (testing) return; testing = true; try { st = await compute.status(); stError = null; } catch (e) { st = null; stError = errorText(e); } testing = false; }
  async function loadLists() { try { lists = await compute.playlists(); listError = null; } catch (e) { listError = errorText(e); } }
  async function disconnect() { try { await compute.disconnect(); st = null; lists = null; sync = null; picked = new Set(); await store.load(); toast(t('settings.compute.gone')); } catch (e) { toast(errorText(e), 'bad'); } }
  async function start(ids: string[]) { starting = true; try { sync = await compute.startSync(ids); poll(); } catch (e) { toast(errorText(e), 'bad'); } starting = false; }
  async function stop() { try { await compute.stopSync(); sync = await compute.sync(); } catch (e) { toast(errorText(e), 'bad'); } }
  let timer: ReturnType<typeof setTimeout>, alive = true;
  /** 下載中每 1.5 秒更新，結束時重新讀取各歌單還缺幾首。 */
  async function poll() { clearTimeout(timer); const was = active; try { sync = await compute.sync(); } catch { /* 下一輪再試 */ } if (!alive) return; if (active) timer = setTimeout(poll, 1500); else if (was) { picked = new Set(); loadLists(); models.hardware(); } }
  onMount(() => { if (host) { check(); loadLists(); poll(); } const every = setInterval(() => { if (host && !document.hidden) check(); }, 15_000); return () => { alive = false; clearTimeout(timer); clearInterval(every); }; });
  const toggle = (id: string) => { const s = new Set(picked); if (!s.delete(id)) s.add(id); picked = s; };
</script>

<Row id="compute" stack>
  {#if host}
    <div class="host"><div><b>{host.name || host.url}</b><small class="num">{host.url}</small>
        {#if st?.online}<small class="ok">{t('settings.compute.online')}</small><small class="num">{[st.gpu ?? t('settings.compute.no_gpu'), st.queued ? t('settings.compute.queued', { n: st.queued }) : t('settings.compute.free'), t('settings.compute.version', { v: st.version })].join('，')}</small>
        {:else if st || stError}<small class="bad" role="alert">{t('settings.compute.offline')}{#if stError}：{stError}{/if}</small>{:else}<small>{t('settings.compute.testing')}</small>{/if}</div>
      <div class="act"><Button busy={testing} onclick={check}>{t('settings.compute.test')}</Button><Button variant="ghost" onclick={() => (ask = true)}>{t('settings.compute.disconnect')}</Button></div></div>
  {:else}
    <form onsubmit={(e) => { e.preventDefault(); pair(); }}><Field label={t('settings.compute.url')} placeholder={t('settings.compute.url_ph')} inputmode="url" autocapitalize="off" autocomplete="off" spellcheck="false" error={urlError} bind:value={url} /><Field label={t('settings.compute.code')} placeholder="000000" inputmode="numeric" maxlength={6} autocomplete="one-time-code" error={codeError} bind:value={code} /><Button type="submit" variant="primary" {busy} disabled={!url.trim() || !code.trim()}>{t('settings.compute.connect')}</Button></form>
    <p class="dim">{t('settings.compute.where')}</p>
  {/if}
  <details><summary>{t('settings.compute.diff')}</summary><p>{t('settings.compute.diff_1')}</p><p>{t('settings.compute.diff_2')}</p></details>
</Row>
{#if host}
  <Switch id="prefer" checked={host.prefer} onchange={(v) => store.save({ models: { compute_host: { prefer: v } } })} />
  <Row id="offline" stack>
    {#if sync && sync.state !== 'done'}
      <div class="sync"><p class="num" role="status"><b>{t(`settings.compute.sync_${sync.state}`)}</b>{t('settings.compute.sync_n', { done: sync.done, total: sync.total, a: bytes(sync.bytes_done), b: bytes(sync.bytes_total) })}{#if left && sync.state === 'running'}　{left}{/if}</p>
        <i role="progressbar" aria-label={t('settings.items.offline.l')} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round((sync.bytes_done / (sync.bytes_total || 1)) * 100)}><u style:transform="scaleX({sync.bytes_done / (sync.bytes_total || 1)})"></u></i>
        {#if sync.error && sync.state === 'failed'}<p class="bad" role="alert">{t(`error.${sync.error.code}`)}</p>{/if}
        <div>{#if active}<Button onclick={stop}>{t('settings.compute.stop')}</Button>{:else}<Button variant="primary" busy={starting} onclick={() => start(sync!.playlist_ids)}>{t('settings.compute.resume')}</Button>{/if}</div></div>
    {/if}
    {#if listError}<p>{t('settings.compute.lists_failed')}：{listError} <Button onclick={loadLists}>{t('common.retry')}</Button></p>
    {:else if !lists}<p class="dim">{t('common.loading')}</p>
    {:else if !lists.length}<p class="dim">{t('settings.compute.no_lists')}</p>
    {:else}<ul>{#each lists as l (l.id)}<li><label class={{ off: !l.missing }}><input type="checkbox" checked={picked.has(l.id) && l.missing > 0} disabled={!l.missing || active} onchange={() => toggle(l.id)} /><span class="cut">{l.name}</span><small class="num">{l.missing ? t('settings.compute.missing', { n: l.count, m: l.missing, size: bytes(l.missing_bytes) }) : t('settings.compute.have', { n: l.count })}</small></label></li>{/each}</ul>
      {#if size > free}<p class="bad" role="alert">{t('settings.models.no_space', { need: bytes(size), free: bytes(free) })}</p>{/if}
      {#if lists.some((l) => l.missing) && !active}<div class="go"><Button variant="primary" busy={starting} disabled={!songs || size > free} onclick={() => start(chosen.map((l) => l.id))}>{songs ? t('settings.compute.get', { n: songs, size: bytes(size) }) : t('settings.compute.get_none')}</Button></div>{/if}{/if}
  </Row>
{/if}
<Confirm bind:open={ask} title={t('settings.compute.gone_ask', { name: host?.name ?? '' })} hint={t('settings.compute.gone_hint')} action={t('settings.compute.disconnect')} onyes={disconnect} />

<style>
  form { display: grid; grid-template-columns: minmax(0, 1fr) 160px auto; gap: 14px; align-items: start; } form > :global(button) { margin-top: 30px; } p { font-size: var(--t-sm); } form + p { margin-top: 10px; }
  .host { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px 24px; } b, small { display: block; } b { font-weight: 700; } small { font-size: var(--t-xs); color: var(--ink-2); } .ok { color: var(--good); } .bad { color: var(--bad); } .act { display: flex; flex-wrap: wrap; gap: 8px; }
  details { margin-top: 14px; } summary { min-height: 44px; display: flex; align-items: center; font-size: var(--t-sm); cursor: pointer; text-decoration: underline; text-underline-offset: 4px; } details p { max-width: 62ch; color: var(--ink-2); margin-bottom: 10px; }
  li label { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; gap: 14px; min-height: 48px; border-top: 1px solid var(--line); cursor: pointer; } input[type='checkbox'] { width: 22px; height: 22px; margin: 0; accent-color: var(--accent); } .off { cursor: default; } .off span { color: var(--ink-2); } .go { display: flex; justify-content: flex-end; margin-top: 14px; }
  .sync { display: grid; gap: 10px; margin-bottom: 18px; } .sync b { display: inline; margin-right: 10px; } i { height: 4px; border-radius: 2px; background: var(--fill-2); overflow: hidden; } u { display: block; height: 100%; background: var(--accent); transform-origin: 0; transition: transform .6s linear; }
  @media (max-width: 759px) { form { grid-template-columns: minmax(0, 1fr); } form > :global(button) { margin: 0; } li label { grid-template-columns: auto minmax(0, 1fr); padding: 8px 0; gap: 2px 14px; } li small { grid-column: 2; } }
</style>
