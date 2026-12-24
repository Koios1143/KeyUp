<script lang="ts">
  import { t } from '@/lib/i18n';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Stepper from '@/lib/ui/Stepper.svelte';
  import Row from './Row.svelte';
  import { limited, proxyOk } from './proxy';
  import { label } from './sections';
  import { store } from './store.svelte';
  import Switch from './Switch.svelte';
  import TextRow from './TextRow.svelte';
  import YtDlp from './YtDlp.svelte';
  const s = $derived(store.s!), i = $derived(s.import), ALL = ['lrclib', 'amll', 'netease', 'qq', 'kugou'] as const, HEIGHTS = ['720', '1080', '1440', '2160'] as const;
  const path = (v: string) => (v && !/^([a-z]:[\\/]|\/|\\\\)/i.test(v) ? t('settings.path_invalid') : null);
</script>

<Row id="confirm"><Segmented label={label('confirm')} value={i.confirm} options={(['always', 'unsure', 'never'] as const).map((v) => ({ value: v, label: t(`settings.import.confirm_${v}`) }))} onchange={(v) => store.save({ import: { confirm: v } })} /></Row>

<h3>{t('settings.import.quality')}</h3>
<Row id="height"><Segmented label={label('height')} value={String(i.max_video_height)} options={HEIGHTS.map((h) => ({ value: h as string, label: t(`settings.import.h${h}`) }))} onchange={(v) => store.save({ import: { max_video_height: Number(v) } })} /></Row>
<Switch id="keep_original" checked={i.keep_original_audio} onchange={(v) => store.save({ import: { keep_original_audio: v } })} />
<Row id="jobs"><Stepper label={label('jobs')} min={1} max={8} value={s.models.parallel_jobs} onchange={(v) => store.save({ models: { parallel_jobs: v } })} /></Row>

<h3>{t('settings.import.sources')}</h3>
<Row id="providers" stack>
  <ul>{#each ALL as p (p)}<li><label><input type="checkbox" checked={i.lyric_providers.includes(p)} onchange={(e) => { const on = e.currentTarget.checked; store.save({ import: { lyric_providers: ALL.filter((x) => (x === p ? on : i.lyric_providers.includes(x))) } }); }} /><span><b>{t(`settings.import.${p}`)}</b>{#if p !== 'lrclib' && p !== 'amll'}<small>{t('settings.import.unofficial')}</small>{/if}</span></label></li>{/each}</ul>
</Row>

<h3>{t('settings.import.connection')}</h3>
<TextRow id="cookies" value={i.cookies_file ?? ''} placeholder={t('settings.import.cookies_ph')} note={i.cookies_file ? t('settings.import.cookies_warn') : null} check={path} onsave={(v) => store.save({ import: { cookies_file: v || null } }, { errors: { invalid_input: t('settings.path_invalid') } })} />
<TextRow id="proxy" value={i.proxy ?? ''} placeholder={t('settings.import.proxy_ph')} inputmode="url" note={i.proxy ? t('settings.import.proxy_note') + (limited(i.proxy) ? t('settings.import.proxy_limited') : '') : null} check={(v) => (proxyOk(v) ? null : t('settings.import.proxy_bad'))} onsave={(v) => store.save({ import: { proxy: v || null } })} />
<YtDlp />

<style>
  ul { display: grid; } label { display: flex; align-items: center; gap: 14px; min-height: var(--ctl); cursor: pointer; } input { width: 20px; height: 20px; margin: 0; accent-color: var(--accent); } b { font-weight: 700; } small { font-size: var(--t-xs); color: var(--ink-2); margin-left: 12px; }
</style>
