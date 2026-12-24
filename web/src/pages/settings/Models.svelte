<script lang="ts">
  import { Download, ExternalLink, Trash2, X } from '@lucide/svelte';
  import { onMount, untrack } from 'svelte';
  import { api, type Lang, type ModelInfo, type ModelTier, type PlanItem, type PlanRequest, upkeep } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { bytes } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import { held, why } from '@/lib/progress';
  import Slider from '@/lib/ui/Slider.svelte';
  import Choice from './Choice.svelte';
  import Compute from './Compute.svelte';
  import Confirm from './Confirm.svelte';
  import Downloads from './Downloads.svelte';
  import { added, byTask, fromModel, LANGS, purpose, removable, sum, taskName, toGet } from './downloads';
  import Hardware from './Hardware.svelte';
  import { models } from './modelStore.svelte';
  import Pick from './Pick.svelte';
  import Row from './Row.svelte';
  import { hint, label } from './sections';
  import { errorText, store, type SettingsPatch } from './store.svelte';
  import Switch from './Switch.svelte';
  import TextRow from './TextRow.svelte';

  const m = $derived(store.s!.models), list = $derived(models.list ?? []), plan = $derived(models.plan), items = $derived(plan?.items ?? []), want = $derived(new Set(items.map((x) => x.id))), missing = $derived(toGet(items));
  const real = (v: ModelTier) => (v === 'auto' ? (models.hw?.recommended_tier ?? 'standard') : v), tierName = (v: ModelTier) => t(`settings.models.${v}.l`);
  let all = $state(false), busy = $state(false), gone = $state<ModelInfo | null>(null), ask = $state(false);
  const first = (x: ModelInfo) => x.tasks.toSorted(byTask)[0], shown = $derived((all ? list : list.filter((x) => want.has(x.id) || x.state !== 'missing')).toSorted((a, b) => byTask(first(a), first(b)))), tools = $derived(items.filter((x) => x.kind !== 'model' && x.state !== 'ready'));
  const tasks = (x: ModelInfo) => purpose(items.find((i) => i.id === x.id) ?? fromModel(x));
  /** 有兩個以上的模型可選、而且目前的語言用得到的工作。 */
  const choices = $derived(Object.keys(plan?.defaults ?? {}).filter((k) => list.filter((x) => x.tasks.includes(k)).length > 1).toSorted(byTask));
  onMount(() => models.use());
  const wanted = $derived(JSON.stringify([m.tier, m.languages, m.overrides, m.split_backing, m.read_titles]));

  // 下載前的清單。`apply` 是同意之後才儲存的設定。
  let sheet = $state(false), rows = $state.raw<PlanItem[]>([]), langs = $state.raw<Lang[]>([]), free = $state(0), apply: (() => Promise<boolean>) | null = null;
  function show(list: PlanItem[], l: Lang[], space: number, then: (() => Promise<boolean>) | null = null) { rows = list; langs = l; free = space; apply = then; sheet = true; }
  async function start(ids: string[]) {
    busy = true;
    try { if (!apply || (await apply())) { await models.install(ids); toast(t('settings.models.started')); } } catch (e) { toast(errorText(e), 'bad'); }
    busy = false;
  }
  /** 變更會用到其他模型的設定：需要下載時先列出內容，取消就維持原樣。`whole` 列出全部，否則只列多出來的。 */
  async function change(req: PlanRequest, patch: SettingsPatch['models'], whole = false) {
    if (busy) return; busy = true;
    const save = () => store.save({ models: patch }), now = items;
    try {
      const next = await api.modelPlan(req), more = added(next.items, now);
      if (more.length) show(whole ? next.items : more, next.languages, next.free_bytes, save);
      else if ((await save()) && req.languages) { spare = removable(next, now); drop = spare.length > 0; }
    } catch (e) { toast(t('settings.models.plan_failed', { e: errorText(e) }), 'bad'); }
    busy = false;
  }
  function lang(l: Lang) { const has = m.languages.includes(l), next = LANGS.filter((x) => (x === l ? !has : m.languages.includes(x))); if (next.length) change({ languages: next }, { languages: next }); }
  let spare = $state.raw<PlanItem[]>([]), drop = $state(false);
  const get = (list: PlanItem[]) => show(list, [], plan?.free_bytes ?? 0);
  async function remove(...x: { id: string; name: string }[]) { try { await models.remove(...x.map((i) => i.id)); toast(t('settings.models.deleted', { name: x.map((i) => i.name).join('、') })); } catch (e) { toast(errorText(e), 'bad'); } }
  async function stop(id: string) { try { await models.stop(id); } catch (e) { toast(errorText(e), 'bad'); } }
  /** 目前的設定需要、而且已經安裝過的 Python 環境才能修復；還沒安裝時由上方的清單下載。 */
  const python = $derived(items.find((x) => x.id === 'python-env')); let redo = $state(false), fixing = $state(false);
  async function repair() { fixing = true; try { await upkeep.repairPython(); toast(t('settings.models.py_started')); } catch (e) { toast(errorText(e, { conflict: t('settings.models.py_busy') }), 'bad'); } await models.refresh(); fixing = false; }
  // 先顯示新的設定，伺服器存好之後才重新計算。
  $effect(() => { void wanted; untrack(() => store.settled().then(() => models.refresh(true))); });
</script>

<Row id="hardware" stack><Hardware /></Row>

<Row id="tier" stack>
  <Choice label={label('tier')} value={m.tier} onchange={(v) => change({ tier: v }, { tier: v }, true)} options={(['auto', 'max', 'standard', 'light', 'off'] as ModelTier[]).map((v) => { const r = real(v); return { value: v, label: tierName(v), hint: t(`settings.models.${v}.h`, { tier: tierName(r) }), tag: models.totals[r] ? t('settings.models.need', { size: bytes(models.totals[r]) }) : undefined }; })} />
</Row>

<Row id="languages" stack>
  <div class="chips">{#each LANGS as l (l)}<Button pressed={m.languages.includes(l)} variant={m.languages.includes(l) ? 'soft' : 'ghost'} disabled={busy} onclick={() => lang(l)}>{t(`common.lang.${l}`)}</Button>{/each}</div>
</Row>

<h3>{t('settings.compute.title')}</h3>
<Compute />

<h3>{t('settings.compute.local')}</h3>
<Row id="models" stack>
  {#if models.listError}<p class="err">{t('settings.models.list_failed')}：{models.listError} <Button onclick={() => models.refresh(true)}>{t('common.retry')}</Button></p>
  {:else if models.list}
    <div class="sum"><p>{!plan ? '' : plan.tier === 'off' && !missing.length ? t('settings.models.off.h') : missing.length ? t('settings.models.missing', { n: missing.length, size: bytes(sum(missing)) }) : models.busy ? '' : t('settings.models.all_ready')}</p>
      {#if missing.length}<Button variant="primary" {busy} onclick={() => show(items, plan!.languages, plan!.free_bytes)}><Download size={20} />{t('settings.models.get_missing')}</Button>{/if}<Button variant="ghost" onclick={() => (all = !all)}>{all ? t('settings.models.show_needed') : t('settings.models.show_all')}</Button></div>
    <ul>
      {#each shown as x (x.id)}
        <li>
          <div class="what"><b>{x.name}</b><p>{tasks(x)}</p><p class="facts num"><span>{bytes(x.bytes)}</span><span>{x.vram_mb ? t('settings.models.vram_need', { n: (x.vram_mb / 1000).toFixed(1) }) : t('settings.models.cpu_ok')}</span><span>{x.license === 'unspecified' ? t('settings.models.licence_none') : x.license}</span>{#if !x.commercial_use}<span class="nc">{t('settings.models.noncommercial')}</span>{/if}</p>{#if why(x)}<p class={{ bad: x.state === 'failed' }}>{why(x)}</p>{/if}</div>
          <div class="do">
            {#if x.state === 'downloading'}<div class="prog"><span class="num">{held(x) ? t('settings.models.checking') : t('settings.models.downloading', { n: Math.round(x.progress * 100) })}</span><i role="progressbar" aria-label={x.name} aria-valuenow={Math.round(x.progress * 100)} aria-valuemin={0} aria-valuemax={100}><u style:transform="scaleX({x.progress})"></u></i></div><IconButton label="{t('settings.models.stop')}：{x.name}" onclick={() => stop(x.id)}><X size={20} /></IconButton>
            {:else if x.state === 'ready'}<span class="st">{want.has(x.id) ? t('settings.models.in_use') : t('settings.models.ready')}</span><IconButton label="{t('common.delete')}：{x.name}" onclick={() => { gone = x; ask = true; }}><Trash2 size={20} /></IconButton>
            {:else}{#if x.state === 'failed'}<span class="st bad">{t('settings.models.failed')}</span>{/if}<Button onclick={() => get([fromModel(x)])}>{x.state === 'failed' ? t('common.retry') : t('settings.download')}</Button>{/if}
            <a href={x.homepage} target="_blank" rel="noreferrer" aria-label="{t('settings.models.homepage')}：{x.name}" title={t('settings.models.homepage')}><ExternalLink size={18} /></a>
          </div>
        </li>
      {/each}
      {#each tools as x (x.id)}
        <li>
          <div class="what"><b>{x.name}</b><p>{purpose(x)}</p><p class="facts num"><span>{t('settings.dl.about', { size: bytes(x.bytes) })}</span><span>{x.license}</span></p>{#if why(x)}<p class={{ bad: x.state === 'failed' }}>{why(x)}</p>{/if}</div>
          <div class="do">
            {#if x.state === 'downloading'}<div class="prog"><span class="num">{held(x) ? t('settings.models.checking') : t('settings.models.downloading', { n: Math.round(x.progress * 100) })}</span><i role="progressbar" aria-label={x.name} aria-valuenow={Math.round(x.progress * 100)} aria-valuemin={0} aria-valuemax={100}><u style:transform="scaleX({x.progress})"></u></i></div>
            {:else}{#if x.state === 'failed'}<span class="st bad">{t('settings.models.failed')}</span>{/if}<Button onclick={() => get([x])}>{x.state === 'failed' ? t('common.retry') : t('settings.download')}</Button>{/if}
            <a href={x.homepage} target="_blank" rel="noreferrer" aria-label="{t('settings.models.homepage')}：{x.name}" title={t('settings.models.homepage')}><ExternalLink size={18} /></a>
          </div>
        </li>
      {/each}
    </ul>
    {#if shown.some((x) => !x.commercial_use)}<p class="dim small">{t('settings.models.nc_note')}</p>{/if}
  {:else}<p class="dim">{t('common.loading')}</p>{/if}
</Row>

<h3>{t('settings.advanced')}</h3>
<Switch id="split_backing" checked={m.split_backing} onchange={(v) => change({ split_backing: v }, { split_backing: v })} />
<Switch id="read_titles" checked={m.read_titles} onchange={(v) => change({ read_titles: v }, { read_titles: v })} />
<Switch id="wait_vram" checked={m.wait_for_vram} onchange={(v) => store.save({ models: { wait_for_vram: v } })} />
{#if m.wait_for_vram}<Row id="min_vram"><div class="s"><Slider label={label('min_vram')} hideLabel min={1000} max={24000} step={500} value={m.min_free_vram_mb} format={(v) => t('settings.models.free_gb', { n: (v / 1000).toFixed(1) })} onchange={(v) => store.save({ models: { min_free_vram_mb: v } })} /></div></Row>{/if}
{#if python && python.state !== 'missing'}<Row id="python" note={why(python) ?? (python.state === 'failed' ? t('settings.models.py_failed') : null)}><Button busy={fixing || python.state === 'downloading'} onclick={() => (redo = true)}>{held(python) ? t('settings.models.checking') : python.state === 'downloading' ? t('settings.models.downloading', { n: Math.round(python.progress * 100) }) : t('settings.models.py_do')}</Button></Row>{/if}
<TextRow id="mirror" value={m.mirror ?? ''} placeholder="https://hf-mirror.com" inputmode="url" check={(v) => (v && !URL.canParse(v) ? t('error.invalid_input') : null)} onsave={(v) => store.save({ models: { mirror: v || null } })} />
{#if choices.length}
  <details id="s-overrides"><summary><b>{label('overrides')}</b><small>{hint('overrides')}</small></summary>
    <div class="over">{#each choices as k (k)}{const def = $derived(plan!.defaults[k])}<div><span>{taskName(k)}</span><Pick label={taskName(k)} value={m.overrides[k] ?? ''} options={[{ value: '', label: t('settings.models.default', { name: list.find((x) => x.id === def)?.name ?? def }) }, ...list.filter((x) => x.tasks.includes(k) && x.id !== def).map((x) => ({ value: x.id, label: x.name }))]} onchange={(v) => { const { [k]: _, ...rest } = m.overrides; change({ overrides: v ? { ...rest, [k]: v } : rest }, { overrides: { [k]: v || null } as Record<string, string> }); }} /></div>{/each}</div>
  </details>
{/if}
<Downloads bind:open={sheet} items={rows} languages={langs} {free} onyes={start} />
<Confirm bind:open={drop} title={t('settings.models.drop')} hint={t('settings.models.drop_hint', { names: spare.map((x) => x.name).join('、'), size: bytes(sum(spare)) })} cancel={t('settings.models.keep')} action={t('settings.models.drop_do', { n: spare.length })} onyes={() => remove(...spare)} />
<Confirm bind:open={ask} title={t('settings.models.delete_ask', { name: gone?.name ?? '' })} hint={t('settings.models.delete_hint', { size: bytes(gone?.bytes ?? 0) })} action={t('common.delete')} onyes={() => gone && remove(gone)} />
<Confirm bind:open={redo} title={t('settings.models.py_ask')} hint={t('settings.models.py_hint', { size: bytes(python?.bytes ?? 0) })} action={t('settings.models.py_do')} onyes={repair} />

<style>
  .s { width: min(calc(320px * var(--scale)), calc(100vw - 32px)); } .s :global(output) { grid-column: 2; } .small { font-size: var(--t-xs); margin-top: 12px; } .err { display: flex; flex-wrap: wrap; align-items: center; gap: 14px; }
  .chips { display: flex; flex-wrap: wrap; gap: 8px; } .chips :global([aria-pressed='false']) { color: var(--ink); box-shadow: inset 0 0 0 1px var(--ink-3); } .sum { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; } .sum p { flex: 1 1 220px; font-weight: 700; }
  li { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; gap: 8px 24px; padding: 14px 0; border-top: 1px solid var(--line); } ul { margin-top: 12px; } li b { font-weight: 700; } .what p { font-size: var(--t-xs); color: var(--ink-2); } .what p.bad { color: var(--bad); } .facts { display: flex; flex-wrap: wrap; gap: 0 16px; } .nc { color: var(--warn); }
  .do { display: flex; align-items: center; gap: 8px; } .do a { display: grid; place-items: center; width: var(--ctl); height: var(--ctl); border-radius: 50%; color: var(--ink-2); } .do a:hover { background: var(--fill-2); color: var(--ink); } .st { font-size: var(--t-xs); color: var(--good); } .bad { color: var(--bad); }
  .prog { width: 170px; display: grid; gap: 6px; font-size: var(--t-xs); } .prog i { height: 4px; border-radius: 2px; background: var(--fill-3); overflow: hidden; } .prog u { display: block; height: 100%; background: var(--accent); transform-origin: 0; transition: transform .4s linear; }
  summary { cursor: pointer; padding: 14px 0; } summary small { display: block; font-size: var(--t-xs); color: var(--ink-2); } .over { display: grid; gap: 8px; } .over > div { display: grid; grid-template-columns: 11em minmax(0, 1fr); align-items: center; gap: 14px; }
  @media (max-width: 759px) { li { grid-template-columns: minmax(0, 1fr); } .do { justify-content: flex-start; } .over > div { grid-template-columns: minmax(0, 1fr); gap: 4px; } }
</style>
