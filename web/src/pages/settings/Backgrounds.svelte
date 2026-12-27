<script lang="ts">
  import { ImagePlus, X } from '@lucide/svelte';
  import { onMount } from 'svelte';
  import type { BackgroundItem, BackgroundWhen } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { prefs } from '@/lib/state/prefs.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { bytes } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import { fromDrop } from '../import/files';
  import BackgroundGrid from './BackgroundGrid.svelte';
  import { ACCEPT, backgrounds as bg, MAX_FILES } from './backgroundStore.svelte';
  import Confirm from './Confirm.svelte';
  import Row from './Row.svelte';
  import { label } from './sections';
  import { store } from './store.svelte';
  import Switch from './Switch.svelte';
  /** Images and videos used for songs without a video or cover. Visible only to the owner. */
  const s = $derived(store.s!.backgrounds),
    own = $derived(prefs.ui.stage.backdrop),
    list = $derived(bg.list ?? []),
    videos = $derived(list.filter((b) => b.kind === 'video').length),
    again = $derived(bg.failed.some((f) => f.again));
  let input = $state<HTMLInputElement>(),
    over = $state(0),
    ask = $state(false),
    which = $state.raw<BackgroundItem | null>(null);
  onMount(() => bg.open());
  const hasFiles = (e: DragEvent) => !!e.dataTransfer?.types.includes('Files');
  async function drop(e: DragEvent) {
    over = 0;
    if (!e.dataTransfer || !hasFiles(e)) return;
    e.preventDefault();
    bg.add((await fromDrop(e.dataTransfer)).map((p) => p.file));
  }
</script>

<!-- Keep the browser from opening the file when the drop misses -->
<svelte:window
  ondragover={(e) => {
    if (hasFiles(e)) e.preventDefault();
  }}
  ondrop={(e) => {
    if (hasFiles(e)) e.preventDefault();
  }}
  onbeforeunload={(e) => {
    if (bg.now) e.preventDefault();
  }}
/>

<h3>{t('settings.bg.title')}</h3>
<Switch
  id="bg_on"
  checked={s.enabled}
  onchange={(v) => store.save({ backgrounds: { enabled: v } })}
/>
{#if s.enabled}
  {#if own === 'color' || own === 'black'}<p class="note">
      {t('settings.bg.own_off', { v: t(`settings.look.backdrop.${own}`) })}
    </p>{/if}
  <Row id="bg_when" stack>
    <Segmented
      label={label('bg_when')}
      value={s.when}
      options={(['no_artwork', 'no_video'] as const).map((v) => ({
        value: v,
        label: t(`settings.bg.when.${v}`),
      }))}
      onchange={(v) => store.save({ backgrounds: { when: v as BackgroundWhen } })}
    />
  </Row>
  <Row id="bg_seconds">
    <div class="s">
      <Slider
        label={label('bg_seconds')}
        hideLabel
        min={5}
        max={120}
        step={5}
        value={s.seconds}
        format={(v) => t('settings.bg.seconds', { n: v })}
        onchange={(v) => store.save({ backgrounds: { seconds: v } })}
      />
    </div>
  </Row>
  <Switch
    id="bg_shuffle"
    checked={s.shuffle}
    onchange={(v) => store.save({ backgrounds: { shuffle: v } })}
  />
{/if}

<div
  role="presentation"
  class={['files', { over: over > 0 }]}
  ondragenter={(e) => {
    if (hasFiles(e)) over++;
  }}
  ondragleave={(e) => {
    if (hasFiles(e)) over = Math.max(0, over - 1);
  }}
  ondrop={drop}
>
  <Row id="bg_files" stack>
    <div class="top">
      <Button onclick={() => input?.click()} disabled={list.length >= MAX_FILES}>
        <ImagePlus size={20} />{t('settings.bg.add')}
      </Button>
      {#if list.length}<span class="dim num">
          {t('settings.bg.sum', {
            n: list.length,
            size: bytes(list.reduce((n, b) => n + b.bytes, 0)),
          })}{#if videos}{t('settings.bg.sum_videos', { n: videos })}{/if}
        </span>{/if}
    </div>
    <input
      bind:this={input}
      type="file"
      multiple
      accept={ACCEPT}
      hidden
      onchange={(e) => {
        bg.add([...(e.currentTarget.files ?? [])]);
        e.currentTarget.value = '';
      }}
    />
    {#if bg.now}{const working = $derived(bg.now.p >= 1)}{const text = $derived(
        t(working ? 'settings.bg.working' : 'settings.bg.adding', { i: bg.done + 1, n: bg.total }),
      )}{const p = $derived((bg.done + (bg.now?.p ?? 0)) / Math.max(1, bg.total))}
      <div class="up">
        <p>
          <b class="num" aria-live="polite">{text}</b><small>
            {bg.now.name}
          </small>{#if working}<small>{t('settings.bg.working_hint')}</small>{/if}
        </p>
        <Button variant="ghost" onclick={() => bg.stop()}>{t('settings.bg.stop')}</Button><i
          role="progressbar"
          aria-label={text}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={Math.round(p * 100)}
        >
          <u style:transform="scaleX({p})"></u>
        </i>
      </div>
    {/if}
    {#if bg.failed.length}
      <div class="bad" role="alert">
        <header>
          <b>{t('settings.bg.failed', { n: bg.failed.length })}</b>{#if again}<Button
              onclick={() => bg.retry()}
            >
              {t('common.retry')}
            </Button>{/if}
        </header>
        <ul>
          {#each bg.failed as f (f.id)}<li>
              <span><b>{f.file.name}</b><small>{f.why}</small></span><IconButton
                label={t('settings.bg.dismiss', { name: f.file.name })}
                onclick={() => bg.dismiss(f.id)}
              >
                <X size={20} />
              </IconButton>
            </li>{/each}
        </ul>
      </div>
    {/if}
    {#if bg.error}<p class="bad-line" role="alert">{bg.error}</p>
      <Button onclick={() => bg.load()}>{t('common.retry')}</Button>
    {:else if !bg.list}<div class="skel" aria-label={t('common.loading')}>
        {#each { length: 3 }, i (i)}<i></i>{/each}
      </div>
    {:else if list.length}<BackgroundGrid
        items={list}
        sortable={!s.shuffle}
        onmove={(a, b) => bg.move(a, b)}
        onremove={(b) => {
          which = b;
          ask = true;
        }}
      />
    {:else if !bg.now}<p class="none">
        {matchMedia('(hover: hover)').matches
          ? t('settings.bg.empty_drop')
          : t('settings.bg.empty')}
      </p>{/if}
  </Row>
</div>
<Confirm
  bind:open={ask}
  title={t('settings.bg.remove_ask', { name: which?.name ?? '' })}
  hint={t('settings.bg.remove_hint')}
  action={t('common.delete')}
  onyes={() => {
    if (which) void bg.remove(which);
  }}
/>

<style>
  .note {
    color: var(--warn);
    font-size: var(--t-xs);
    max-width: 60ch;
  }
  .s {
    width: min(calc(300px * var(--scale)), calc(100vw - 32px));
  }
  .s :global(output) {
    grid-column: 2;
  }
  .files {
    border-radius: 12px;
    outline: 2px dashed transparent;
    outline-offset: 10px;
    transition: outline-color 0.18s;
  }
  .over {
    outline-color: rgb(255 255 255 / 0.7);
  }
  .top {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 16px;
    font-size: var(--t-sm);
  }
  .none {
    margin-top: 16px;
    color: var(--ink-2);
    max-width: 60ch;
  }
  .up {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 4px 12px;
    margin-top: 18px;
  }
  .up p {
    min-width: 0;
  }
  .up i {
    grid-column: 1 / -1;
    height: 4px;
    border-radius: 2px;
    background: var(--fill-2);
    overflow: hidden;
  }
  u {
    display: block;
    height: 100%;
    background: var(--accent);
    transform-origin: 0;
    transition: transform 0.3s linear;
  }
  b,
  small {
    display: block;
    font-size: var(--t-sm);
  }
  b {
    font-weight: 700;
  }
  small {
    color: var(--ink-2);
    font-size: var(--t-xs);
  }
  .up small {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .bad {
    margin-top: 18px;
  }
  .bad header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-height: 44px;
  }
  .bad li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 6px 0;
    border-top: 1px solid var(--line);
  }
  .bad li span {
    min-width: 0;
  }
  .bad li b {
    overflow-wrap: anywhere;
  }
  .bad small,
  .bad-line {
    color: var(--bad);
  }
  .bad-line {
    margin: 16px 0 10px;
  }
  .skel {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(calc(150px * var(--scale)), 1fr));
    gap: 14px;
    margin-top: 18px;
  }
  .skel i {
    aspect-ratio: 16 / 9;
    border-radius: var(--radius);
    background: var(--fill);
  }
</style>
