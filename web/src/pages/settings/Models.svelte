<script lang="ts">
  import { Download, ExternalLink, Trash2, X } from '@lucide/svelte';
  import { onMount, untrack } from 'svelte';
  import {
    api,
    type Lang,
    type ModelInfo,
    type PlanItem,
    type PresetId,
    type PlanRequest,
    upkeep,
  } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { bytes } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import { held, why } from '@/lib/progress';
  import Slider from '@/lib/ui/Slider.svelte';
  import Choice from './Choice.svelte';
  import Confirm from './Confirm.svelte';
  import Downloads from './Downloads.svelte';
  import {
    added,
    byTask,
    forDuets,
    fromModel,
    LANGS,
    noncommercial,
    purpose,
    removable,
    sum,
    taskName,
    toGet,
    unlicensed,
  } from './downloads';
  import Hardware from './Hardware.svelte';
  import ModelFolder from './ModelFolder.svelte';
  import { models } from './modelStore.svelte';
  import { blockText, gpuMemory, patchOf, picks, presetHint, vramLine } from './options';
  import Pick from './Pick.svelte';
  import Row from './Row.svelte';
  import { label } from './sections';
  import { errorText, store, type SettingsPatch } from './store.svelte';
  import Switch from './Switch.svelte';
  import TextRow from './TextRow.svelte';

  const m = $derived(store.s!.models),
    list = $derived(models.list ?? []),
    plan = $derived(models.plan),
    items = $derived(plan?.items ?? []),
    want = $derived(new Set(items.map((x) => x.id))),
    missing = $derived(toGet(items));
  type Way = PresetId | 'custom' | 'off';
  const opt = $derived(models.options),
    way = $derived<Way | null>(m.tier === 'off' ? 'off' : opt ? (opt.current ?? 'custom') : null);
  const ways = $derived([
    ...(opt?.presets ?? []).map((p) => ({
      value: p.id as Way,
      label: t(`settings.models.${p.id}.l`),
      hint: presetHint(p),
      tag: [
        p.recommended ? t('settings.models.recommended') : '',
        t('settings.models.need', { size: bytes(p.bytes) }),
      ]
        .filter(Boolean)
        .join('　'),
      blocked: p.blocked && blockText(p.blocked),
    })),
    ...(way === 'custom'
      ? [
          {
            value: 'custom' as Way,
            label: t('settings.models.custom.l'),
            hint: t('settings.models.custom.h'),
            tag: t('settings.models.need', { size: bytes(opt!.bytes) }),
          },
        ]
      : []),
    { value: 'off' as Way, label: t('settings.models.off.l'), hint: t('settings.models.off.h') },
  ]);
  /** Choosing a preset replaces individually specified models. */
  function choose(v: Way) {
    if (v === 'custom') return;
    if (v === 'off') {
      change({ tier: 'off' }, { tier: 'off' });
      return;
    }
    const p = picks(
      opt!.presets.find((x) => x.id === v)!,
      models.hw,
    );
    change(p, patchOf(p, m.overrides), true);
  }
  let busy = $state(false),
    gone = $state<ModelInfo | null>(null),
    ask = $state(false);
  const first = (x: ModelInfo) => x.tasks.toSorted(byTask)[0],
    sorted = $derived(list.toSorted((a, b) => byTask(first(a), first(b))));
  /**
   * The list is split into four groups: not ready, for duet songs (optional), downloaded, and
   * unused by the current settings.
   */
  const pair = $derived(sorted.filter(forDuets)),
    rest = $derived(sorted.filter((x) => !forDuets(x))),
    pending = $derived(
      rest.filter((x) => (x.state === 'missing' ? want.has(x.id) : x.state !== 'ready')),
    ),
    got = $derived(rest.filter((x) => x.state === 'ready')),
    others = $derived(rest.filter((x) => x.state === 'missing' && !want.has(x.id)));
  const idle = $derived(got.filter((x) => !want.has(x.id))),
    tools = $derived(items.filter((x) => x.kind !== 'model' && x.state !== 'ready'));
  const tasks = (x: ModelInfo) => purpose(items.find((i) => i.id === x.id) ?? fromModel(x));
  /**
   * Tasks with two or more models to choose from that the current languages use. Those that cannot
   * run on this computer list the reason and cannot be selected.
   */
  const choices = $derived(
    m.tier === 'off'
      ? []
      : Object.entries(opt?.choices ?? {}).toSorted((a, b) => byTask(a[0], b[0])),
  );
  onMount(() => models.use());
  const wanted = $derived(
    JSON.stringify([m.tier, m.languages, m.overrides, m.split_backing, m.read_titles]),
  );

  // The list shown before downloading. `apply` is the settings saved only after agreeing.
  let sheet = $state(false),
    rows = $state.raw<PlanItem[]>([]),
    langs = $state.raw<Lang[]>([]),
    free = $state(0),
    apply: (() => Promise<boolean>) | null = null;
  function show(
    list: PlanItem[],
    l: Lang[],
    space: number,
    then: (() => Promise<boolean>) | null = null,
  ) {
    rows = list;
    langs = l;
    free = space;
    apply = then;
    sheet = true;
  }
  async function start(ids: string[]) {
    busy = true;
    try {
      if (!apply || (await apply())) {
        await models.install(ids);
        toast(t('settings.models.started'));
      }
    } catch (e) {
      toast(errorText(e, moving), 'bad');
    }
    busy = false;
  }
  /**
   * Change a setting that uses other models: when downloads are needed, list them first; canceling
   * leaves things as they were. `whole` lists everything, otherwise only the additions.
   */
  async function change(req: PlanRequest, patch: SettingsPatch['models'], whole = false) {
    if (busy) return;
    busy = true;
    const save = () => store.save({ models: patch }),
      now = items;
    try {
      const next = await api.modelPlan(req),
        more = added(next.items, now);
      if (more.length) show(whole ? next.items : more, next.languages, next.free_bytes, save);
      else if ((await save()) && req.languages) {
        spare = removable(next, now);
        drop = spare.length > 0;
      }
    } catch (e) {
      toast(t('settings.models.plan_failed', { e: errorText(e) }), 'bad');
    }
    busy = false;
  }
  function lang(l: Lang) {
    const has = m.languages.includes(l),
      next = LANGS.filter((x) => (x === l ? !has : m.languages.includes(x)));
    if (next.length) change({ languages: next }, { languages: next });
  }
  function moved() {
    void models.hardware();
    void models.refresh();
  }
  const moving = { conflict: t('settings.models.folder.wait') };
  let spare = $state.raw<PlanItem[]>([]),
    drop = $state(false);
  const get = (list: PlanItem[]) => show(list, [], plan?.free_bytes ?? 0);
  async function remove(...x: { id: string; name: string }[]) {
    try {
      await models.remove(...x.map((i) => i.id));
      toast(t('settings.models.deleted', { name: x.map((i) => i.name).join(t('common.sep.and')) }));
    } catch (e) {
      toast(errorText(e, moving), 'bad');
    }
  }
  async function stop(id: string) {
    try {
      await models.stop(id);
    } catch (e) {
      toast(errorText(e), 'bad');
    }
  }
  /**
   * Only a Python environment that the current settings need and that was installed before can be
   * repaired; one not installed yet is downloaded from the list above.
   */
  const python = $derived(items.find((x) => x.id === 'python-env'));
  let redo = $state(false),
    fixing = $state(false);
  async function repair() {
    fixing = true;
    try {
      await upkeep.repairPython();
      toast(t('settings.models.py_started'));
    } catch (e) {
      toast(errorText(e, { conflict: t('settings.models.py_busy') }), 'bad');
    }
    await models.refresh();
    fixing = false;
  }
  // Show the new setting first, and recompute only after the server has saved it.
  $effect(() => {
    void wanted;
    untrack(() => store.settled().then(() => models.refresh(true)));
  });
  /** Total GPU memory, rounded down to 500 MB. */
  const card = $derived(Math.floor((gpuMemory(models.hw) || 24000) / 500) * 500);
  /** A Mac shares its memory with everything, so nothing waits for free GPU memory there. */
  const shared = $derived(!!models.hw?.gpus.some((g) => g.mps));
</script>

{#snippet model(x: ModelInfo)}
  <li>
    <div class="what">
      <b>{x.name}</b>
      <p>{tasks(x)}</p>
      <p class="facts num">
        <span>{bytes(x.bytes)}</span><span>
          {x.vram_mb
            ? t('settings.models.vram_need', { n: (x.vram_mb / 1000).toFixed(1) })
            : t('settings.models.cpu_ok')}
        </span><span>
          {x.license === 'unspecified' ? t('settings.models.licence_none') : x.license}
        </span>{#if noncommercial(x)}<span class="nc">
            {t('settings.models.noncommercial')}
          </span>{/if}
      </p>
      {#if why(x)}<p class={{ bad: x.state === 'failed' }}>{why(x)}</p>{/if}
    </div>
    <div class="do">
      {#if x.state === 'downloading'}<div class="prog">
          <span class="num">
            {held(x)
              ? t('settings.models.checking')
              : t('settings.models.downloading', { n: Math.round(x.progress * 100) })}
          </span><i
            role="progressbar"
            aria-label={x.name}
            aria-valuenow={Math.round(x.progress * 100)}
            aria-valuemin={0}
            aria-valuemax={100}
          >
            <u style:transform="scaleX({x.progress})"></u>
          </i>
        </div>
        <IconButton
          label="{t('settings.models.stop')}{t('common.sep.colon')}{x.name}"
          onclick={() => stop(x.id)}
        >
          <X size={20} />
        </IconButton>
      {:else if x.state === 'ready'}<span class={['st', { idle: !want.has(x.id) && !forDuets(x) }]}>
          {want.has(x.id)
            ? t('settings.models.in_use')
            : forDuets(x)
              ? t('settings.models.ready')
              : t('settings.models.idle')}
        </span><IconButton
          label="{t('common.delete')}{t('common.sep.colon')}{x.name}"
          onclick={() => {
            gone = x;
            ask = true;
          }}
        >
          <Trash2 size={20} />
        </IconButton>
      {:else}{#if x.state === 'failed'}<span class="st bad">
            {t('settings.models.failed')}
          </span>{/if}<Button onclick={() => get([fromModel(x)])}>
          {x.state === 'failed' ? t('common.retry') : t('settings.download')}
        </Button>{/if}
      <a
        href={x.homepage}
        target="_blank"
        rel="noreferrer"
        aria-label="{t('settings.models.homepage')}{t('common.sep.colon')}{x.name}"
        title={t('settings.models.homepage')}
      >
        <ExternalLink size={18} />
      </a>
    </div>
  </li>
{/snippet}
{#snippet tool(x: PlanItem)}
  <li>
    <div class="what">
      <b>{x.name}</b>
      <p>{purpose(x)}</p>
      <p class="facts num">
        <span>{t('settings.dl.about', { size: bytes(x.bytes) })}</span><span>{x.license}</span>
      </p>
      {#if why(x)}<p class={{ bad: x.state === 'failed' }}>{why(x)}</p>{/if}
    </div>
    <div class="do">
      {#if x.state === 'downloading'}<div class="prog">
          <span class="num">
            {held(x)
              ? t('settings.models.checking')
              : t('settings.models.downloading', { n: Math.round(x.progress * 100) })}
          </span><i
            role="progressbar"
            aria-label={x.name}
            aria-valuenow={Math.round(x.progress * 100)}
            aria-valuemin={0}
            aria-valuemax={100}
          >
            <u style:transform="scaleX({x.progress})"></u>
          </i>
        </div>
      {:else}{#if x.state === 'failed'}<span class="st bad">
            {t('settings.models.failed')}
          </span>{/if}<Button onclick={() => get([x])}>
          {x.state === 'failed' ? t('common.retry') : t('settings.download')}
        </Button>{/if}
      <a
        href={x.homepage}
        target="_blank"
        rel="noreferrer"
        aria-label="{t('settings.models.homepage')}{t('common.sep.colon')}{x.name}"
        title={t('settings.models.homepage')}
      >
        <ExternalLink size={18} />
      </a>
    </div>
  </li>
{/snippet}

<Row id="hardware" stack><Hardware /></Row>

<Row id="tier" stack>
  {#if opt}
    <Choice label={label('tier')} value={way} onchange={choose} options={ways} />
    {#if m.tier !== 'off'}{#if opt.blocked}<p class="warn">
          {t('settings.models.cannot')}{blockText(opt.blocked)}
        </p>{:else if vramLine(opt.vram_mb, models.hw)}<p class="dim small num">
          {vramLine(opt.vram_mb, models.hw)}
        </p>{/if}{/if}
  {:else if !models.listError}<p class="dim">{t('common.loading')}</p>{/if}
</Row>

<Row id="languages" stack>
  <div class="chips">
    {#each LANGS as l (l)}<Button
        pressed={m.languages.includes(l)}
        variant={m.languages.includes(l) ? 'soft' : 'ghost'}
        disabled={busy}
        onclick={() => lang(l)}
      >
        {t(`common.lang.${l}`)}
      </Button>{/each}
  </div>
</Row>

<h3>{t('settings.compute.local')}</h3>
<p class="dim small">
  {t('settings.compute.elsewhere')}
  <a class="u" href="/settings/share?f=compute">{t('settings.section.share')}</a>
</p>
<Row id="model_folder" stack><ModelFolder onmoved={moved} /></Row>
<Row id="models" stack>
  {#if models.listError}<p class="err">
      {t('settings.models.list_failed')}{t('common.sep.colon')}{models.listError}
      <Button onclick={() => models.refresh(true)}>{t('common.retry')}</Button>
    </p>
  {:else if models.list}
    <div class="sum">
      <p>
        {!plan
          ? ''
          : plan.tier === 'off' && !missing.length
            ? t('settings.models.off.h')
            : missing.length
              ? t('settings.models.missing', { n: missing.length, size: bytes(sum(missing)) })
              : models.busy
                ? ''
                : t('settings.models.all_ready')}
      </p>
      {#if missing.length}<Button
          variant="primary"
          {busy}
          onclick={() => show(items, plan!.languages, plan!.free_bytes)}
        >
          <Download size={20} />{t('settings.models.get_missing')}
        </Button>{/if}
    </div>
    {#if pending.length || tools.length}<ul>
        {#each pending as x (x.id)}{@render model(x)}{/each}{#each tools as x (x.id)}{@render tool(
            x,
          )}{/each}
      </ul>{/if}
    {#if pair.length && m.tier !== 'off'}<section>
        <h4>{t('settings.models.duet')}</h4>
        <p class="dim small">{t('settings.models.duet_h')}</p>
        <ul>
          {#each pair as x (x.id)}{@render model(x)}{/each}
        </ul>
      </section>{/if}
    {#if got.length}<details class="grp">
        <summary>
          <b>
            {t('settings.models.got', { n: got.length, size: bytes(sum(got)) })}
          </b>{#if idle.length}<small>
              {t('settings.models.idle_h', { n: idle.length, size: bytes(sum(idle)) })}
            </small>{/if}
        </summary>
        <ul>
          {#each got as x (x.id)}{@render model(x)}{/each}
        </ul>
      </details>{/if}
    {#if others.length}<details class="grp">
        <summary>
          <b>{t('settings.models.others', { n: others.length })}</b><small>
            {t('settings.models.others_h')}
          </small>
        </summary>
        <ul>
          {#each others as x (x.id)}{@render model(x)}{/each}
        </ul>
      </details>{/if}
    {#if list.some(noncommercial)}<p class="dim small">
        {t('settings.models.nc_note')}
      </p>{/if}{#if list.some(unlicensed)}<p class="dim small">
        {t('settings.models.none_note')}
      </p>{/if}
  {:else}<p class="dim">{t('common.loading')}</p>{/if}
</Row>

<details class="adv">
  <summary>
    <b>{t('settings.models.advanced')}</b><small>{t('settings.models.advanced_h')}</small>
  </summary>
  {#if choices.length}
    <Row id="overrides" stack>
      <div class="over">
        {#each choices as [k, of] (k)}{const def = $derived(plan?.defaults[k])}
          <div>
            <span>{taskName(k)}</span><Pick
              label={taskName(k)}
              value={m.overrides[k] ?? ''}
              options={[
                {
                  value: '',
                  label: t('settings.models.default', {
                    name: of.find((x) => x.id === def)?.name ?? def ?? '',
                  }),
                },
                ...of
                  .filter((x) => x.id !== def || m.overrides[k] === x.id)
                  .map((x) => ({
                    value: x.id,
                    label: x.blocked
                      ? `${x.name}${t('common.sep.open')}${blockText(x.blocked)}${t('common.sep.close')}`
                      : x.name,
                    disabled: !!x.blocked,
                  })),
              ]}
              onchange={(v) => {
                const { [k]: _, ...rest } = m.overrides;
                change(
                  { overrides: v ? { ...rest, [k]: v } : rest },
                  { overrides: { [k]: v || null } as Record<string, string> },
                );
              }}
            />
          </div>{/each}
      </div>
    </Row>
  {/if}
  <Switch
    id="split_backing"
    checked={m.split_backing}
    onchange={(v) => change({ split_backing: v }, { split_backing: v })}
  />
  <Switch
    id="read_titles"
    checked={m.read_titles}
    onchange={(v) => change({ read_titles: v }, { read_titles: v })}
  />
  {#if !shared}<Switch
      id="wait_vram"
      checked={m.wait_for_vram}
      onchange={(v) => store.save({ models: { wait_for_vram: v } })}
    />{/if}
  {#if m.wait_for_vram && !shared}<Row id="min_vram">
      <div class="s">
        <Slider
          label={label('min_vram')}
          hideLabel
          min={0}
          max={card}
          step={500}
          value={m.start_vram_mb ?? 0}
          format={(v) =>
            v
              ? t('settings.models.free_gb', { n: (v / 1000).toFixed(1) })
              : t('settings.models.free_auto')}
          onchange={(v) => store.save({ models: { start_vram_mb: v || null } })}
        />
      </div>
    </Row>{/if}
  {#if python && python.state !== 'missing'}<Row
      id="python"
      note={why(python) ?? (python.state === 'failed' ? t('settings.models.py_failed') : null)}
    >
      <Button busy={fixing || python.state === 'downloading'} onclick={() => (redo = true)}>
        {held(python)
          ? t('settings.models.checking')
          : python.state === 'downloading'
            ? t('settings.models.downloading', { n: Math.round(python.progress * 100) })
            : t('settings.models.py_do')}
      </Button>
    </Row>{/if}
  <TextRow
    id="mirror"
    value={m.mirror ?? ''}
    placeholder="https://hf-mirror.com"
    inputmode="url"
    check={(v) => (v && !URL.canParse(v) ? t('error.invalid_input') : null)}
    onsave={(v) => store.save({ models: { mirror: v || null } })}
  />
</details>
<Downloads bind:open={sheet} items={rows} languages={langs} {free} onyes={start} />
<Confirm
  bind:open={drop}
  title={t('settings.models.drop')}
  hint={t('settings.models.drop_hint', {
    names: spare.map((x) => x.name).join(t('common.sep.and')),
    size: bytes(sum(spare)),
  })}
  cancel={t('settings.models.keep')}
  action={t('settings.models.drop_do', { n: spare.length })}
  onyes={() => remove(...spare)}
/>
<Confirm
  bind:open={ask}
  title={t('settings.models.delete_ask', { name: gone?.name ?? '' })}
  hint={t('settings.models.delete_hint', { size: bytes(gone?.bytes ?? 0) })}
  action={t('common.delete')}
  onyes={() => gone && remove(gone)}
/>
<Confirm
  bind:open={redo}
  title={t('settings.models.py_ask')}
  hint={t('settings.models.py_hint', { size: bytes(python?.bytes ?? 0) })}
  action={t('settings.models.py_do')}
  onyes={repair}
/>

<style>
  .s {
    width: min(calc(320px * var(--scale)), calc(100vw - 32px));
  }
  .s :global(output) {
    grid-column: 2;
  }
  .small {
    font-size: var(--t-xs);
    margin-top: 12px;
  }
  .err {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 14px;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .chips :global([aria-pressed='false']) {
    color: var(--ink);
    box-shadow: inset 0 0 0 1px var(--ink-3);
  }
  .sum {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
  }
  .sum p {
    flex: 1 1 220px;
    font-weight: 700;
  }
  li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 8px 24px;
    padding: 14px 0;
    border-top: 1px solid var(--line);
  }
  ul {
    margin-top: 12px;
  }
  li b {
    font-weight: 700;
  }
  .what p {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .what p.bad {
    color: var(--bad);
  }
  .facts {
    display: flex;
    flex-wrap: wrap;
    gap: 0 16px;
  }
  .nc {
    color: var(--warn);
  }
  .do {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .do a {
    display: grid;
    place-items: center;
    width: var(--ctl);
    height: var(--ctl);
    border-radius: 50%;
    color: var(--ink-2);
  }
  .do a:hover {
    background: var(--fill-2);
    color: var(--ink);
  }
  .st {
    font-size: var(--t-xs);
    color: var(--good);
  }
  .st.idle {
    color: var(--ink-2);
  }
  .bad {
    color: var(--bad);
  }
  .prog {
    width: 170px;
    display: grid;
    gap: 6px;
    font-size: var(--t-xs);
  }
  .prog i {
    height: 4px;
    border-radius: 2px;
    background: var(--fill-3);
    overflow: hidden;
  }
  .prog u {
    display: block;
    height: 100%;
    background: var(--accent);
    transform-origin: 0;
    transition: transform 0.4s linear;
  }
  .warn {
    color: var(--warn);
    margin-top: 12px;
    max-width: 60ch;
  }
  .adv {
    margin-top: 28px;
    border-top: 1px solid var(--line);
  }
  section {
    margin-top: 28px;
  }
  h4 {
    font-weight: 700;
  }
  section .small {
    margin-top: 0;
    max-width: 60ch;
  }
  .grp {
    border-top: 1px solid var(--line);
    margin-top: 16px;
  }
  .grp + .grp {
    margin-top: 0;
  }
  .grp ul {
    margin-top: 0;
  }
  summary {
    cursor: pointer;
    padding: 18px 0;
  }
  summary small {
    display: block;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .over {
    display: grid;
    gap: 8px;
  }
  .over > div {
    display: grid;
    grid-template-columns: 11em minmax(0, 1fr);
    align-items: center;
    gap: 14px;
  }
  @media (max-width: 759px) {
    li {
      grid-template-columns: minmax(0, 1fr);
    }
    .do {
      justify-content: flex-start;
    }
    .over > div {
      grid-template-columns: minmax(0, 1fr);
      gap: 4px;
    }
  }
</style>
