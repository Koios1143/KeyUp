<script lang="ts">
  import { untrack } from 'svelte';
  import { t } from '@/lib/i18n';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Stepper from '@/lib/ui/Stepper.svelte';
  import Choice from './Choice.svelte';
  import Cookies from './Cookies.svelte';
  import { langNames } from './downloads';
  import { lacking, modeOf, remember, remembered, SOURCES } from './lyricMode';
  import { models } from './modelStore.svelte';
  import MusicServers from './MusicServers.svelte';
  import Row from './Row.svelte';
  import { limited, proxyOk } from './proxy';
  import { label } from './sections';
  import { store } from './store.svelte';
  import Switch from './Switch.svelte';
  import TextRow from './TextRow.svelte';
  import YtDlp from './YtDlp.svelte';
  const s = $derived(store.s!),
    i = $derived(s.import),
    HEIGHTS = ['720', '1080', '1440', '2160'] as const;
  const mode = $derived(modeOf(i.lyric_providers)),
    away = $derived(s.models.compute_hosts.length > 0),
    tier = $derived(models.plan?.tier ?? s.models.tier),
    lack = $derived(models.plan && models.list ? lacking(models.plan, models.list) : null);
  // Transcription needs a model, so check whether it is installed only when selected; when another
  // computer does the processing, that one decides.
  $effect(() => {
    if (mode === 'listen' && !away)
      return untrack(() => {
        void models.refresh();
        return models.use();
      });
  });
  function setMode(v: 'search' | 'listen') {
    if (v === mode) return;
    if (v === 'listen') remember(i.lyric_providers);
    store.save({ import: { lyric_providers: v === 'listen' ? [] : remembered() } });
  }
  function source(p: string, on: boolean) {
    remember(i.lyric_providers);
    store.save({
      import: {
        lyric_providers: SOURCES.filter((x) => (x === p ? on : i.lyric_providers.includes(x))),
      },
    });
  }
</script>

<Switch
  id="simple_mode"
  checked={i.mode === 'simple'}
  onchange={(v) => store.save({ import: { mode: v ? 'simple' : 'full' } })}
/>
<Row id="confirm">
  <Segmented
    label={label('confirm')}
    value={i.confirm}
    options={(['always', 'unsure', 'never'] as const).map((v) => ({
      value: v,
      label: t(`settings.import.confirm_${v}`),
    }))}
    onchange={(v) => store.save({ import: { confirm: v } })}
  />
</Row>

<h3>{t('settings.import.quality')}</h3>
<Row id="height">
  <Segmented
    label={label('height')}
    value={String(i.max_video_height)}
    options={HEIGHTS.map((h) => ({ value: h as string, label: t(`settings.import.h${h}`) }))}
    onchange={(v) => store.save({ import: { max_video_height: Number(v) } })}
  />
</Row>
<Switch
  id="keep_original"
  checked={i.keep_original_audio}
  onchange={(v) => store.save({ import: { keep_original_audio: v } })}
/>
<Row id="jobs">
  <Stepper
    label={label('jobs')}
    min={1}
    max={8}
    value={s.models.parallel_jobs}
    onchange={(v) => store.save({ models: { parallel_jobs: v } })}
  />
</Row>

<h3>{t('settings.import.sources')}</h3>
<Row id="lyric_mode" stack>
  <Choice
    label={label('lyric_mode')}
    value={mode}
    options={(['search', 'listen'] as const).map((v) => ({
      value: v,
      label: t(`settings.import.lyrics_${v}`),
      hint: t(`settings.import.lyrics_${v}_h`),
    }))}
    onchange={setMode}
  />
</Row>
{#if mode === 'search'}
  <Row id="providers" stack>
    <ul>
      {#each SOURCES as p (p)}<li>
          <label>
            <input
              type="checkbox"
              checked={i.lyric_providers.includes(p)}
              onchange={(e) => source(p, e.currentTarget.checked)}
            /><span>
              <b>{t(`settings.import.${p}`)}</b>{#if p !== 'lrclib' && p !== 'amll'}<small>
                  {t('settings.import.unofficial')}
                </small>{/if}
            </span>
          </label>
        </li>{/each}
    </ul>
  </Row>
{:else}
  <div class="about" id="s-providers">
    {#if !away}
      {#if tier === 'off'}<p class="warn">
          {t('settings.import.listen_off')}
          <a href="/settings/models?f=tier">{t('settings.import.listen_tier')}</a>
        </p>
      {:else if lack?.langs.length}<p class="warn">
          {t(lack.coming ? 'settings.import.listen_coming' : 'settings.import.listen_missing', {
            langs: langNames(lack.langs),
          })}
          <a href="/settings/models?f=models">
            {t(lack.coming ? 'settings.import.listen_progress' : 'settings.import.listen_get')}
          </a>
        </p>
      {:else if tier === 'light'}<p class="warn">
          {t('settings.import.listen_light')}
          <a href="/settings/models?f=tier">{t('settings.import.listen_tier')}</a>
        </p>{/if}
    {/if}
    <p>{t('settings.import.listen_note')}</p>
  </div>
{/if}

<h3>{t('settings.import.connection')}</h3>
<MusicServers />
<Cookies />
<TextRow
  id="proxy"
  value={i.proxy ?? ''}
  placeholder={t('settings.import.proxy_ph')}
  inputmode="url"
  note={i.proxy
    ? t('settings.import.proxy_note') + (limited(i.proxy) ? t('settings.import.proxy_limited') : '')
    : null}
  check={(v) => (proxyOk(v) ? null : t('settings.import.proxy_bad'))}
  onsave={(v) => store.save({ import: { proxy: v || null } })}
/>
<YtDlp />

<style>
  .about {
    display: grid;
    gap: 6px;
    padding: 0 0 14px;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .about p {
    max-width: 60ch;
  }
  .warn {
    color: var(--warn);
  }
  .about a {
    display: inline-block;
    padding: 12px 0;
    margin: -12px 0;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  ul {
    display: grid;
  }
  label {
    display: flex;
    align-items: center;
    gap: 14px;
    min-height: var(--ctl);
    cursor: pointer;
  }
  input {
    width: 20px;
    height: 20px;
    margin: 0;
    accent-color: var(--accent);
  }
  b {
    font-weight: 700;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
    margin-left: 12px;
  }
</style>
