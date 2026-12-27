<!--
  Edit one skin. Each item is saved as soon as it changes, and the preview on the left follows
  immediately.
-->
<script lang="ts">
  import { Copy, Download, Play, Plus, X } from '@lucide/svelte';
  import { onDestroy } from 'svelte';
  import { api, ApiFail, type Skin } from '@/lib/api';
  import type { CssProblem, SkinTheme } from '@/lib/api/types';
  import { t, type Key } from '@/lib/i18n';
  import { fileOf, JUDGES, RANKS, SOUNDS, stem } from '@/lib/skin/overlay';
  import { skin } from '@/lib/state/skin.svelte';
  import { sound } from '@/lib/state/sound.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import { bytes } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import Pick from '../settings/Pick.svelte';
  import { cssText, fileAt, lineRange, plainName, TEMPLATE, withField } from './css';
  import { FIELDS, type Field as F } from './fields';
  import Slot from './Slot.svelte';
  import { why } from './store.svelte';
  let { s }: { s: Skin } = $props();

  const PIC = 'image/png,image/webp,image/jpeg',
    FONT = '.woff2,.ttf,.otf',
    SOUND = '.flac,.wav,.mp3,.m4a,.ogg,audio/*',
    RANK_TEXT = (r: string) => (r === 'sss_plus' ? 'SSS+' : r.toUpperCase());
  // The content being edited stays here; the theme returned by the server may be older than what is
  // on screen.
  // svelte-ignore state_referenced_locally
  const id = s.id,
    first = { name: s.name, author: s.author, version: s.version, theme: s.theme };
  let name = $state(first.name),
    author = $state(first.author),
    version = $state(first.version),
    theme = $state.raw<SkinTheme>(first.theme),
    css = $state<string | null>(null),
    problems = $state.raw<CssProblem[]>([]),
    cssState = $state<'' | 'ok' | 'bad'>(''),
    waiting = $state(0),
    dirty = $state(0),
    busy = $state<Record<string, boolean>>({}),
    area = $state<HTMLTextAreaElement>();
  void api.skinCss(id).then(
    (r) => (css ??= r.css),
    () => (css ??= ''),
  );

  // ---- Saving. Send one at a time so the order stays correct ----
  let chain: Promise<unknown> = Promise.resolve();
  function send(
    job: () => Promise<Skin>,
    fail = (e: unknown) => toast(why(e), 'bad'),
  ): Promise<void> {
    waiting++;
    const p = chain.then(async () => {
      try {
        const r = await job();
        skin.swap({ ...r, theme });
      } catch (e) {
        fail(e);
      } finally {
        waiting--;
      }
    });
    chain = p;
    return p;
  }
  const later = new Map<string, { id: ReturnType<typeof setTimeout>; run: () => void }>();
  /**
   * Wait a moment before sending during continuous edits; send anything pending immediately on
   * leaving this page.
   */
  function soon(key: string, run: () => void, ms = 500) {
    const old = later.get(key);
    if (old) clearTimeout(old.id);
    const go = () => {
      later.delete(key);
      dirty = later.size;
      run();
    };
    later.set(key, { id: setTimeout(go, ms), run: go });
    dirty = later.size;
  }
  onDestroy(() => {
    for (const x of [...later.values()]) {
      clearTimeout(x.id);
      x.run();
    }
  });
  const info = () => {
    if (name.trim())
      soon(
        'info',
        () =>
          void send(() =>
            api.editSkin(id, { name: name.trim(), author: author.trim(), version: version.trim() }),
          ),
        700,
      );
  };
  function field(f: F, v: unknown) {
    theme = withField(theme, f.group, f.key, v);
    skin.swap({ ...s, theme });
    soon('theme', () => {
      const now = theme;
      void send(() => api.editSkin(id, { theme: now }));
    });
  }
  function write() {
    cssState = '';
    soon(
      'css',
      () => {
        const text = css ?? '';
        void send(
          async () => {
            const r = await api.editSkin(id, { css: text });
            if (css === text) {
              problems = [];
              cssState = 'ok';
            }
            return r;
          },
          (e) => {
            if (css !== text) return;
            if (e instanceof ApiFail && e.css.length) {
              problems = e.css;
              cssState = 'bad';
            } else toast(why(e), 'bad');
          },
        );
      },
      700,
    );
  }

  // ---- Files ----
  const has = $derived(new Set(s.files.map((f) => stem(f.path)))),
    at = (place: string) => {
      const f = fileAt(s, place);
      return f ? fileOf(s, f.path) : null;
    };
  function put(place: string, f: File) {
    busy[place] = true;
    return send(
      () => api.putSkinFile(id, place, f),
      (e) => toast(t('skin.failed', { name: f.name, why: why(e) }), 'bad'),
    ).then(() => {
      delete busy[place];
    });
  }
  function drop(place: string) {
    busy[place] = true;
    return send(() => api.deleteSkinFile(id, place)).then(() => {
      delete busy[place];
    });
  }
  const inside = (dir: string) => s.files.filter((f) => f.path.startsWith(`${dir}/`)),
    names = (dir: string) => inside(dir).map((f) => stem(f.path).slice(dir.length + 1));
  const stages = $derived(
      inside('backgrounds').filter((f) => stem(f.path) !== 'backgrounds/songs'),
    ),
    extra = $derived([
      ...inside('images'),
      ...inside('fonts').filter((f) => stem(f.path) !== 'fonts/lyrics'),
    ]);
  async function many(dir: string, list: File[], taken: string[]) {
    const used = [...taken];
    for (const f of list) {
      const n = plainName(f.name, used);
      used.push(n);
      await put(`${dir}/${n}`, f);
    }
  }
  const isFont = (f: File) => /\.(woff2|ttf|otf)$/i.test(f.name);
  async function assets(list: File[]) {
    await many(
      'images',
      list.filter((f) => !isFont(f)),
      names('images'),
    );
    await many('fonts', list.filter(isFont), [...names('fonts'), 'lyrics']);
  }
  async function copy(path: string) {
    try {
      await navigator.clipboard.writeText(`url(${path})`);
      toast(t('skin.ed.copied', { name: path }));
    } catch {
      /* Without permission, the file name is on the screen. */
    }
  }
  let fontIn = $state<HTMLInputElement>(),
    assetIn = $state<HTMLInputElement>(),
    soundIn = $state<HTMLInputElement>(),
    soundAt = '';
  const lyricFont = $derived(fileAt(s, 'fonts/lyrics'));

  const jump = (p: CssProblem) => {
    if (!area || css === null) return;
    const [a, b] = lineRange(css, p.line);
    area.focus();
    area.setSelectionRange(a, b);
    area.scrollTop = Math.max(0, (p.line - 4) * parseFloat(getComputedStyle(area).lineHeight));
  };
  function template() {
    const a = document.createElement('a');
    a.href = URL.createObjectURL(new Blob([TEMPLATE], { type: 'text/css' }));
    a.download = 'style.css';
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  }
  /** Tab indents. After pressing Esc, Tab moves to the next field as usual. */
  let free = false;
  function keys(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      free = true;
      return;
    }
    if (e.key !== 'Tab' || free || e.shiftKey) {
      if (e.key !== 'Tab') free = false;
      return;
    }
    e.preventDefault();
    area!.setRangeText('  ', area!.selectionStart, area!.selectionEnd, 'end');
    css = area!.value;
    write();
  }
  const value = (f: F) =>
    ((f.group === 'theme' ? theme : theme[f.group]) as Record<string, unknown>)[f.key] ?? null;
  const word = (f: F, v: string) => t(`settings.look.${(f as { word: string }).word}.${v}` as Key),
    unit = (f: F) => (v: number) =>
      (f as { unit: string }).unit === 'px'
        ? t('settings.look.px', { n: v })
        : t('settings.look.percent', { n: Math.round(v * 100) });
  const NAMES = ['a', 'b', 'c', 'd', 'all'] as const;
</script>

<p class="dim state" role="status">{waiting || dirty ? t('skin.ed.saving') : t('skin.ed.auto')}</p>

<section>
  <h3>{t('skin.ed.about')}</h3>
  <p class="dim">{t('skin.ed.info_hint')}</p>
  <div class="two">
    <Field label={t('skin.ed.name')} bind:value={name} maxlength={60} oninput={info} /><Field
      label={t('skin.ed.author')}
      bind:value={author}
      maxlength={60}
      oninput={info}
    /><Field label={t('skin.ed.version')} bind:value={version} maxlength={20} oninput={info} />
  </div>
</section>

<section>
  <h3>{t('skin.parts.ranks')}</h3>
  <p class="dim">{t('skin.ed.ranks_hint')}</p>
  <div class="grid five">
    {#each RANKS as r (r)}{const p = $derived(`ranks/${r}`)}<Slot
        label={RANK_TEXT(r)}
        accept={PIC}
        url={at(p)}
        busy={busy[p]}
        onpick={([f]) => put(p, f)}
        onremove={has.has(p) ? () => drop(p) : undefined}
      >
        <span class="rk">{RANK_TEXT(r)}</span>
      </Slot>{/each}
  </div>
</section>
<section>
  <h3>{t('skin.parts.judges')}</h3>
  <p class="dim">{t('skin.ed.judges_hint')}</p>
  <div class="grid three">
    {#each JUDGES as j (j)}{const p = $derived(`judges/${j}`)}<Slot
        label={t(`stage.judge.${j}`)}
        accept={PIC}
        url={at(p)}
        busy={busy[p]}
        onpick={([f]) => put(p, f)}
        onremove={has.has(p) ? () => drop(p) : undefined}
      >
        <span class="rk">{t(`stage.judge.${j}`)}</span>
      </Slot>{/each}
  </div>
</section>
<section>
  <h3>{t('skin.parts.stage_backgrounds')}</h3>
  <p class="dim">{t('skin.ed.stage_hint')}</p>
  <div class="grid three">
    {#each stages as f, i (f.path)}{const p = $derived(stem(f.path))}<Slot
        wide
        label={t('skin.ed.back_n', { n: i + 1 })}
        note={f.width ? `${f.width} × ${f.height}` : ''}
        accept={PIC}
        url={fileOf(s, f.path)}
        busy={busy[p]}
        onpick={([x]) => put(p, x)}
        onremove={() => drop(p)}
      />{/each}
    <Slot
      wide
      many
      show={false}
      label={t('skin.parts.stage_backgrounds')}
      accept={PIC}
      onpick={(l) => many('backgrounds', l, [...names('backgrounds'), 'songs'])}
    />
  </div>
</section>
<section>
  <h3>{t('skin.parts.list_background')}</h3>
  <p class="dim">{t('skin.ed.list_hint')}</p>
  <div class="grid three">
    <Slot
      wide
      show={false}
      label={t('skin.parts.list_background')}
      accept={PIC}
      url={at('backgrounds/songs')}
      busy={busy['backgrounds/songs']}
      onpick={([f]) => put('backgrounds/songs', f)}
      onremove={has.has('backgrounds/songs') ? () => drop('backgrounds/songs') : undefined}
    />
  </div>
</section>

<section>
  <h3>{t('skin.parts.lyric_font')}</h3>
  <p class="dim">{t('skin.ed.font_hint')}</p>
  <div class="file">
    {#if lyricFont}<b class="cut">{lyricFont.path}</b><span class="dim num">
        {bytes(lyricFont.bytes)}
      </span>{/if}<Button busy={busy['fonts/lyrics']} onclick={() => fontIn?.click()}>
      {t(lyricFont ? 'skin.ed.replace' : 'skin.ed.add')}
    </Button>{#if lyricFont}<IconButton
        label={t('skin.ed.take_out', { name: t('skin.parts.lyric_font') })}
        onclick={() => drop('fonts/lyrics')}
      >
        <X />
      </IconButton>{/if}
  </div>
  <input
    bind:this={fontIn}
    type="file"
    accept={FONT}
    hidden
    onchange={(e) => {
      const f = e.currentTarget.files?.[0];
      e.currentTarget.value = '';
      if (f) void put('fonts/lyrics', f);
    }}
  />
</section>

<section>
  <h3>{t('skin.parts.sounds')}</h3>
  <p class="dim">{t('skin.ed.sounds_hint')}</p>
  <ul>
    {#each SOUNDS as n (n)}{const p = $derived(`sounds/${n}`)}{const f = $derived(
        fileAt(s, p),
      )}{const label = $derived(t(`skin.ed.sound.${n}`))}
      <li class="file">
        <b class="cut">{label}</b>{#if f}<span class="dim num">
            {t('settings.look.seconds', {
              n: Math.max(0.1, Math.round((f.duration_ms ?? 0) / 100) / 10),
            })}
          </span><IconButton
            label={t('skin.ed.play', { name: label })}
            onclick={() => sound.try(fileOf(s, f.path))}
          >
            <Play />
          </IconButton>{/if}<Button
          busy={busy[p]}
          onclick={() => {
            soundAt = p;
            soundIn?.click();
          }}
        >
          {t(f ? 'skin.ed.replace' : 'skin.ed.add')}
        </Button>{#if f}<IconButton
            label={t('skin.ed.take_out', { name: label })}
            onclick={() => drop(p)}
          >
            <X />
          </IconButton>{/if}
      </li>{/each}
  </ul>
  <input
    bind:this={soundIn}
    type="file"
    accept={SOUND}
    hidden
    onchange={(e) => {
      const f = e.currentTarget.files?.[0];
      e.currentTarget.value = '';
      if (f) void put(soundAt, f);
    }}
  />
</section>

<section>
  <h3>{t('skin.ed.theme')}</h3>
  <p class="dim">{t('skin.ed.theme_hint')}</p>
  <ul>
    {#each FIELDS as f (f.group + f.key)}{const v = $derived(value(f))}{const label = $derived(
        t(`skin.ed.${f.name}` as Key),
      )}
      <li class="fld">
        <label class="use">
          <input
            type="checkbox"
            checked={v !== null}
            onchange={(e) => field(f, e.currentTarget.checked ? f.from(skin.look) : undefined)}
          /><b>{label}</b>
        </label>
        {#if v !== null}<div class="val">
            {#if f.kind === 'colors'}{#each NAMES as p, i (p)}<input
                  type="color"
                  aria-label={t(`settings.look.color_${p}`)}
                  title={t(`settings.look.color_${p}`)}
                  value={(v as string[])[i]}
                  oninput={(e) =>
                    field(
                      f,
                      (v as string[]).map((c, k) => (k === i ? e.currentTarget.value : c)),
                    )}
                />{/each}
            {:else if f.kind === 'color'}<input
                type="color"
                aria-label={label}
                value={v as string}
                oninput={(e) => field(f, e.currentTarget.value)}
              />
            {:else if f.kind === 'flag'}<input
                type="checkbox"
                role="switch"
                aria-label={label}
                checked={v as boolean}
                onchange={(e) => field(f, e.currentTarget.checked)}
              />
            {:else if f.kind === 'pick'}<Pick
                {label}
                value={v as string}
                options={f.of.map((o) => ({ value: o, label: word(f, o) }))}
                onchange={(x) => field(f, x)}
              />
            {:else if f.kind === 'range'}<div class="rng">
                <Slider
                  {label}
                  hideLabel
                  min={f.min}
                  max={f.max}
                  step={f.step}
                  value={v as number}
                  format={unit(f)}
                  oninput={(x) => field(f, x)}
                />
              </div>{/if}
          </div>{/if}
      </li>{/each}
  </ul>
</section>

<section>
  <h3>{t('skin.ed.images')}</h3>
  <p class="dim">{t('skin.ed.images_hint')}</p>
  {#if extra.length}<ul>
      {#each extra as f (f.path)}{const p = $derived(stem(f.path))}
        <li class="file">
          {#if f.width}<img src={fileOf(s, f.path)} alt="" />{/if}<code class="cut">
            {f.path}
          </code><span class="dim num">{bytes(f.bytes)}</span><IconButton
            label={t('skin.ed.copy')}
            onclick={() => copy(f.path)}
          >
            <Copy />
          </IconButton><IconButton
            label={t('skin.ed.take_out', { name: f.path })}
            disabled={busy[p]}
            onclick={() => drop(p)}
          >
            <X />
          </IconButton>
        </li>{/each}
    </ul>{/if}
  <Button onclick={() => assetIn?.click()}><Plus size={20} />{t('skin.ed.add')}</Button><input
    bind:this={assetIn}
    type="file"
    accept="{PIC},{FONT}"
    multiple
    hidden
    onchange={(e) => {
      const l = [...(e.currentTarget.files ?? [])];
      e.currentTarget.value = '';
      void assets(l);
    }}
  />
</section>

<section>
  <div class="hd">
    <h3 id="css-h">{t('skin.ed.css')}</h3>
    <Button variant="ghost" onclick={template}>
      <Download size={20} />{t('skin.ed.template')}
    </Button>
  </div>
  <p class="dim" id="css-d">{t('skin.ed.css_hint')}</p>
  <textarea
    bind:this={area}
    class={{ bad: cssState === 'bad' }}
    value={css ?? ''}
    disabled={css === null}
    aria-labelledby="css-h"
    aria-describedby="css-d css-e"
    aria-invalid={cssState === 'bad'}
    spellcheck="false"
    autocapitalize="off"
    autocomplete="off"
    wrap="off"
    rows="18"
    onkeydown={keys}
    oninput={(e) => {
      css = e.currentTarget.value;
      write();
    }}></textarea>
  <div id="css-e" role="status">
    {#if cssState === 'bad'}<p class="err">{t('skin.ed.css_bad', { n: problems.length })}</p>
      <ul class="probs">
        {#each problems as p, i (i)}<li>
            <button type="button" onclick={() => jump(p)}>{cssText(p)}</button>
          </li>{/each}
      </ul>{:else if cssState === 'ok'}<p class="dim">{t('skin.ed.css_ok')}</p>{/if}
  </div>
</section>

<style>
  .state {
    font-size: var(--t-sm);
    margin-bottom: 8px;
  }
  section {
    padding: 22px 0 26px;
    border-top: 1px solid var(--line);
  }
  h3 {
    font-size: 20px;
    font-weight: 900;
  }
  section > p {
    font-size: var(--t-sm);
    margin: 2px 0 14px;
    text-wrap: pretty;
  }
  .hd {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .two {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
    gap: 14px;
  }
  .grid {
    display: grid;
    gap: 14px 10px;
  }
  .five {
    grid-template-columns: repeat(5, minmax(0, 1fr));
  }
  .three {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
  .rk {
    font-size: 22px;
    letter-spacing: -0.02em;
  }
  ul {
    margin-bottom: 10px;
  }
  li + li {
    border-top: 1px solid var(--line);
  }
  .file {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 56px;
  }
  .file > b,
  .file > code {
    flex: 1;
    min-width: 0;
    font-weight: 700;
  }
  .file > span {
    font-size: var(--t-sm);
  }
  .file img {
    width: 40px;
    height: 40px;
    object-fit: contain;
  }
  code {
    font-family: ui-monospace, Consolas, monospace;
    font-size: var(--t-sm);
  }
  .fld {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.2fr);
    align-items: center;
    gap: 4px 16px;
    min-height: 56px;
    padding: 6px 0;
  }
  .use {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 44px;
    cursor: pointer;
  }
  .use b {
    font-weight: 700;
  }
  .use:has(:not(:checked)) b {
    color: var(--ink-2);
  }
  .use input {
    width: 20px;
    height: 20px;
    margin: 0;
    accent-color: #fff;
    flex: none;
  }
  .val {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }
  .rng {
    width: 100%;
  }
  .rng :global(output) {
    grid-column: 2;
  }
  input[type='color'] {
    width: 46px;
    height: 40px;
    padding: 0;
    border: 0;
    border-radius: 10px;
    background: none;
    cursor: pointer;
  }
  input[type='color']::-webkit-color-swatch-wrapper {
    padding: 0;
  }
  input[type='color']::-webkit-color-swatch {
    border: 1px solid var(--line);
    border-radius: 10px;
  }
  input[role='switch'] {
    appearance: none;
    position: relative;
    width: 44px;
    height: 26px;
    margin: 0;
    border-radius: 13px;
    background: var(--fill-3);
    cursor: pointer;
    transition: background 0.18s;
  }
  input[role='switch']::after {
    content: '';
    position: absolute;
    left: 3px;
    top: 3px;
    width: 20px;
    height: 20px;
    border-radius: 50%;
    background: #fff;
    transition: transform 0.2s var(--ease);
  }
  input[role='switch']:checked {
    background: #fff;
  }
  input[role='switch']:checked::after {
    transform: translateX(18px);
    background: #0b0b0d;
  }
  textarea {
    display: block;
    width: 100%;
    resize: vertical;
    padding: 14px 16px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: rgb(255 255 255 / 0.04);
    font:
      500 14px/1.6 ui-monospace,
      Consolas,
      monospace;
    tab-size: 2;
    white-space: pre;
    overflow: auto;
  }
  textarea.bad {
    border-color: var(--bad);
  }
  #css-e {
    padding-top: 10px;
    font-size: var(--t-sm);
    min-height: 34px;
  }
  .err {
    color: var(--bad);
    font-weight: 700;
  }
  .probs {
    margin: 6px 0 0;
  }
  .probs button {
    width: 100%;
    min-height: 44px;
    text-align: left;
    font-weight: 500;
  }
  .probs button:hover {
    text-decoration: underline;
  }
  @media (max-width: 859px) {
    .five {
      grid-template-columns: repeat(auto-fill, minmax(96px, 1fr));
    }
  }
  @media (max-width: 480px) {
    .fld {
      display: flex;
      flex-wrap: wrap;
    }
    .use {
      flex: 1;
    }
    .val:has(.rng),
    .val:has(:nth-child(5)) {
      flex-basis: 100%;
      justify-content: flex-start;
    }
    .three {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
</style>
