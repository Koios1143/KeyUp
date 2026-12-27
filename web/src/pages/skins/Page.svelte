<!--
  Skin management: list on the left, preview in the middle, part toggles on the right, and where to
  apply it below.
-->
<script lang="ts">
  import { ArrowLeft, Check, Download, Pencil, Plus, Trash2, Upload } from '@lucide/svelte';
  import { onMount } from 'svelte';
  import { go, router } from '@/app/router.svelte';
  import { api, type Skin } from '@/lib/api';
  import type { SkinPart } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { fileOf, JUDGES, PARTS, partsOf, RANKS } from '@/lib/skin/overlay';
  import { rounded, corner } from '@/lib/songs/plate';
  import { prefs } from '@/lib/state/prefs.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { skin } from '@/lib/state/skin.svelte';
  import { sound } from '@/lib/state/sound.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { bytes } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Logo from '@/lib/ui/Logo.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import { fromDrop } from '../import/files';
  import Confirm from '../settings/Confirm.svelte';
  import Editor from './Editor.svelte';
  import Frame from './Frame.svelte';
  import { ACCEPT, create, imports, why } from './store.svelte';

  const owner = $derived(session.isOwner),
    items = $derived<(Skin | null)[]>([null, ...skin.list.items]),
    mine = $derived(prefs.ui.skin),
    host = $derived(skin.list.active);
  /**
   * The skin being viewed; an empty string is the built-in one. On first open it is the one in use.
   */
  const at = $derived(router.query.get('id') ?? skin.choice.id ?? ''),
    cur = $derived(skin.list.items.find((s) => s.id === at) ?? null),
    editing = $derived(!!cur && owner && router.query.has('edit'));
  const onHost = $derived(host.id === (cur?.id ?? null)),
    onMe = $derived(!!mine && (mine.id ?? null) === (cur?.id ?? null));
  let picked = $state<HTMLInputElement>(),
    over = $state(0),
    asking = $state(false),
    loose = $state.raw<Record<string, SkinPart[]>>({});
  /**
   * Parts turned off: when in use, changes apply to that choice; when not yet in use, they are kept
   * on this page first.
   */
  const off = $derived<SkinPart[]>(
      !cur ? [] : onMe ? mine!.off : onHost ? host.off : (loose[cur.id] ?? []),
    ),
    parts = $derived(cur ? partsOf(cur) : null);
  const show = (id: string, edit = false) =>
    go(`/settings/skins?id=${id}${edit ? '&edit' : ''}`, true);
  onMount(() => {
    void skin.load();
  });
  let rail = $state<HTMLElement>();
  /** On phones the list is horizontal, so scroll the selected one into view. */
  $effect(() => {
    void [at, items.length, rowW];
    const li = rail?.querySelector('.on')?.parentElement;
    if (rail && li && rail.scrollWidth > rail.clientWidth)
      rail.scrollTo({ left: li.offsetLeft - (rail.clientWidth - li.clientWidth) / 2 });
  });

  async function guard(f: () => Promise<void> | void) {
    try {
      await f();
    } catch (e) {
      toast(why(e), 'bad');
    }
  }
  function part(p: SkinPart, on: boolean) {
    if (!cur) return;
    const next = on ? off.filter((x) => x !== p) : [...off, p],
      c = { id: cur.id, off: next };
    if (onMe) skin.forMe(c);
    else if (onHost && owner) void guard(() => skin.forHost(c));
    else if (onHost) skin.forMe(c);
    else loose = { ...loose, [cur.id]: next };
  }
  /** Pressing the one in use again stops using it. */
  const forHost = () =>
    guard(async () => {
      const use = !onHost || !cur;
      await skin.forHost(use && cur ? { id: cur.id, off: [...off] } : { id: null, off: [] });
      if (mine) skin.forMe(null);
      toast(use && cur ? t('skin.applied_host', { name: cur.name }) : t('skin.host_plain'));
    });
  function forMe() {
    if (onMe) {
      skin.forMe(null);
      toast(t('skin.me_host'));
      return;
    }
    skin.forMe({ id: cur?.id ?? null, off: [...off] });
    toast(cur ? t('skin.applied_me', { name: cur.name }) : t('skin.me_plain'));
  }
  async function take(files: File[]) {
    const s = await imports.add(files);
    if (s) show(s.id);
  }
  async function drop(e: DragEvent) {
    if (!e.dataTransfer?.types.includes('Files')) return;
    e.preventDefault();
    over = 0;
    if (owner && !editing) await take((await fromDrop(e.dataTransfer)).map((x) => x.file));
  }
  const files = (e: DragEvent) => owner && !editing && !!e.dataTransfer?.types.includes('Files');
  async function make() {
    const s = await create(session.me?.profile.name ?? '');
    if (s) {
      toast(t('skin.created', { name: s.name }));
      show(s.id, true);
    }
  }
  const remove = () =>
    guard(async () => {
      const s = cur!;
      await api.deleteSkin(s.id);
      toast(t('skin.deleted', { name: s.name }));
      show('');
      await skin.load();
    });

  const some = (n: number, all: number) => (n >= all ? t('skin.all') : t('skin.some', { n }));
  function about(p: SkinPart, n: number): string {
    if (off.includes(p)) return t('skin.own');
    const th = cur!.theme;
    if (p === 'ranks') return some(n, RANKS.length);
    if (p === 'judges') return some(n, JUDGES.length);
    if (p === 'stage_backgrounds' || p === 'list_background') return t('skin.pictures', { n });
    if (p === 'lyric_font')
      return cur!.files.some((f) => f.path.startsWith('fonts/lyrics.'))
        ? t('skin.fonts', { n: 1 })
        : t(`settings.look.font.${(th.font ?? 'noto-sans') as 'kai'}`);
    if (p === 'sounds') return t('skin.sounds_n', { n });
    if (p === 'colors') return th.colors ? t('skin.colors_n', { n: 5 }) : t('skin.shape');
    if (p === 'song_row') return t(`settings.look.song_row.${th.song_row!}`);
    if (p === 'css') return 'style.css';
    const set = Object.values(p === 'lyrics' ? th.lyrics : th.pitch).filter(
      (v) => v != null,
    ).length;
    if (set === 1 && p === 'lyrics' && th.lyrics.layout)
      return t(`settings.look.layout.${th.lyrics.layout}`);
    if (set === 1 && p === 'pitch' && th.pitch.style)
      return t(`settings.look.style.${th.pitch.style}`);
    return t('skin.style', { n: set });
  }
  const face = (s: Skin | null) => {
    const f =
      s?.files.find((x) => x.path.startsWith('backgrounds/')) ??
      s?.files.find((x) => x.path.startsWith('images/'));
    return s && f ? fileOf(s, f.path) : null;
  };
  let rowW = $state(0),
    rowH = $state(0);
  const slant = $derived(rowH * 0.2),
    edge = $derived(
      rounded(
        [
          [slant, 0],
          [rowW, 0],
          [rowW - slant, rowH],
          [0, rowH],
        ],
        corner(rowH, prefs.ui.theme.radius_px + 2),
      ),
    );
  /** Up and down keys move to another, as in song selection. */
  function arrows(e: KeyboardEvent) {
    const d = e.key === 'ArrowDown' ? 1 : e.key === 'ArrowUp' ? -1 : 0;
    if (!d) return;
    e.preventDefault();
    const i = items.findIndex((s) => (s?.id ?? '') === (cur?.id ?? '')),
      n = items[Math.max(0, Math.min(items.length - 1, i + d))];
    show(n?.id ?? '');
    (e.currentTarget as HTMLElement)
      .querySelectorAll('button')
      [Math.max(0, Math.min(items.length - 1, i + d))]?.focus();
  }
</script>

<svelte:head><title>{t('skin.title')}</title></svelte:head>
<svelte:window
  ondragenter={(e) => {
    if (files(e)) over++;
  }}
  ondragleave={(e) => {
    if (files(e) && over) over--;
  }}
  ondragover={(e) => {
    if (e.dataTransfer?.types.includes('Files')) e.preventDefault();
  }}
  ondrop={drop}
/>

<main class={{ edit: editing }}>
  <header>
    <IconButton
      label={t('common.back')}
      onclick={() => (editing ? show(cur!.id) : go('/settings/appearance'))}
    >
      <ArrowLeft />
    </IconButton>
    <h1>{editing ? t('skin.ed.title') : t('skin.title')}</h1>
    {#if editing}<div class="r">
        <Button variant="primary" onclick={() => show(cur!.id)}>{t('skin.done')}</Button>
      </div>
    {:else if owner}<div class="r">
        <Button busy={!!imports.now} onclick={() => picked?.click()}>
          <Download size={20} />{t('skin.import')}
        </Button><Button variant="ghost" onclick={make}>
          <Plus size={20} />{t('skin.create')}
        </Button><input
          bind:this={picked}
          type="file"
          accept={ACCEPT}
          hidden
          onchange={(e) => {
            const f = [...(e.currentTarget.files ?? [])];
            e.currentTarget.value = '';
            void take(f);
          }}
        />
      </div>{/if}
  </header>
  {#if imports.now}<p class="note num" role="status">
      {t('skin.importing', { name: imports.now.name })}<i style:--p={imports.now.p}></i>
    </p>{:else if imports.error}<p class="note bad" role="alert">{imports.error}</p>{/if}
  {#if skin.off}<p class="note" role="status">
      {t('skin.escape_off')}<Button
        onclick={() => {
          skin.toggle();
          toast(t('skin.on_tab'));
        }}
      >
        {t('skin.turn_on')}
      </Button>
    </p>{/if}

  <div class="cols">
    {#if !editing}<section class="pick">
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <ul bind:this={rail} onkeydown={arrows} aria-label={t('skin.title')}>
          {#each items as s, i (s?.id ?? '')}{const on = $derived(
              (s?.id ?? '') === (cur?.id ?? ''),
            )}{const pic = $derived(face(s))}
            <li>
              <button
                type="button"
                class={{ on }}
                aria-current={on ? 'true' : undefined}
                onclick={() => show(s?.id ?? '')}
                bind:clientWidth={
                  () => rowW,
                  (v) => {
                    if (!i) rowW = v;
                  }
                }
                bind:clientHeight={
                  () => rowH,
                  (v) => {
                    if (!i) rowH = v;
                  }
                }
                style:clip-path={rowW ? `path('${edge}')` : null}
              >
                {#if pic}<img src={pic} alt="" loading="lazy" />{:else if s}<span
                    class="tone"
                    style:--x={s.theme.colors?.[0] ?? '#fff'}
                    style:--y={s.theme.colors?.[1] ?? '#9ccaff'}
                  ></span>{:else}<span class="mark"><Logo size={56} /></span>{/if}<span class="sh"
                ></span>
                <span class="tx">
                  <b class="cut">{s?.name ?? 'KeyUp'}</b><small class="cut">
                    {s ? s.author || t('skin.no_author') : t('skin.builtin')}
                  </small>{#if (s?.id ?? null) === skin.choice.id}<em>
                      {mine ? t(session.me ? 'skin.used_me' : 'skin.device') : t('skin.used_host')}
                    </em>{/if}
                </span>
                {#if on}<span class="ck"><Check size={22} /></span><svg aria-hidden="true">
                    <path d={edge} />
                  </svg>{/if}
              </button>
            </li>
          {/each}
        </ul>
        {#if skin.loaded && !skin.list.items.length}<p class="dim">
            {owner ? t('skin.empty') : t('skin.empty_member')}
          </p>{/if}
      </section>{/if}

    <section class="see" aria-label={t('skin.preview')}><Frame skin={cur} {off} /></section>

    <section class="info">
      {#if editing && cur}{#key cur.id}<Editor s={cur} />{/key}
      {:else}
        <h2>{cur?.name ?? 'KeyUp'}</h2>
        <p class="dim num by">
          {cur
            ? [
                cur.author ? t('skin.by', { name: cur.author }) : t('skin.no_author'),
                cur.version ? t('skin.version', { v: cur.version }) : '',
                bytes(cur.bytes),
              ]
                .filter(Boolean)
                .join('　')
            : t('skin.builtin')}
        </p>
        {#if cur && parts}
          {#if parts.size}<ul class="parts" aria-label={t('skin.has')}>
              {#each PARTS as p (p)}{const n = $derived(parts.get(p))}{#if n}<li>
                    <label>
                      <b>{t(`skin.parts.${p}`)}</b><span class={['num', { dim: off.includes(p) }]}>
                        {about(p, n)}
                      </span><input
                        type="checkbox"
                        role="switch"
                        checked={!off.includes(p)}
                        onchange={(e) => part(p, e.currentTarget.checked)}
                      />
                    </label>
                  </li>{/if}{/each}
            </ul>
          {:else}<p class="dim">{t('skin.nothing')}</p>{/if}
          {#if parts.has('sounds')}<div class="vol">
              <Slider
                label={t('skin.volume')}
                value={sound.volume}
                step={0.05}
                format={(v) =>
                  v ? t('settings.look.percent', { n: Math.round(v * 100) }) : t('skin.volume_off')}
                oninput={(v) => sound.setVolume(v)}
              />
            </div>{/if}
          <div class="acts">
            {#if owner}<Button onclick={() => show(cur.id, true)}>
                <Pencil size={20} />{t('skin.edit')}
              </Button><a class="dl" href={api.skinUrl(cur.id)} download>
                <Upload size={20} />{t('skin.export')}
              </a><Button variant="ghost" onclick={() => (asking = true)}>
                <Trash2 size={20} />{t('skin.remove')}
              </Button>{/if}
          </div>
        {:else}<p class="dim">{t('skin.builtin_rest')}</p>{/if}
        <p class="dim esc">{t('skin.escape')}</p>
      {/if}
    </section>
  </div>

  {#if !editing}<footer>
      <b>{t('skin.apply_to')}</b>
      <div class="to" role="group" aria-label={t('skin.apply_to')}>
        {#if owner}<button
            type="button"
            aria-pressed={onHost && !mine}
            title={t('skin.host_hint')}
            onclick={forHost}
          >
            {t('skin.host')}
          </button>{/if}<button type="button" aria-pressed={onMe} onclick={forMe}>
          {t(session.me ? 'skin.account' : 'skin.device')}
        </button>
      </div>
      <span class="dim">{cur ? t('skin.rest') : t('skin.builtin_rest')}</span>
    </footer>{/if}
</main>
{#if over}<div class="drop" role="status"><p>{t('skin.drop')}</p></div>{/if}
<Confirm
  bind:open={asking}
  title={t('skin.delete_q', { name: cur?.name ?? '' })}
  hint={t('skin.delete_h')}
  action={t('skin.remove')}
  onyes={remove}
/>

<style>
  main {
    min-height: 100dvh;
    display: grid;
    grid-template-rows: auto auto auto 1fr auto;
  }
  main > * {
    grid-column: 1;
  }
  .cols {
    grid-row: 4;
  }
  footer {
    grid-row: 5;
  }
  header {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: calc(20px + env(safe-area-inset-top)) 52px 0 40px;
    min-height: 84px;
  }
  h1 {
    font-size: 28px;
  }
  .r {
    margin-left: auto;
    display: flex;
    gap: 8px;
  }
  .note {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 16px;
    margin: 8px 52px 0;
    font-weight: 700;
  }
  .bad {
    color: var(--bad);
  }
  .note i {
    flex: 0 1 240px;
    height: 4px;
    border-radius: 2px;
    background: linear-gradient(90deg, var(--ink) calc(var(--p) * 100%), var(--fill-2) 0);
  }
  .cols {
    display: grid;
    grid-template-columns: minmax(300px, 400px) minmax(0, 1fr) minmax(300px, 340px);
    gap: 48px;
    padding: 20px 52px 40px;
    align-items: start;
  }
  .edit .cols {
    grid-template-columns: minmax(0, 1.1fr) minmax(0, 1fr);
  }
  .edit .see {
    position: sticky;
    top: 20px;
  }
  .pick ul {
    display: grid;
    gap: 10px;
    margin-bottom: 18px;
  }
  .pick button {
    position: relative;
    display: block;
    width: 100%;
    height: 88px;
    background: #101013;
    text-align: left;
    overflow: hidden;
  }
  .pick img,
  .pick .tone,
  .mark,
  .sh {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
  .pick img {
    object-fit: cover;
    object-position: 50% 30%;
  }
  .tone {
    background: linear-gradient(
      100deg,
      #101013 30%,
      color-mix(in oklab, var(--y) 34%, #101013),
      color-mix(in oklab, var(--x) 60%, #101013)
    );
  }
  .mark {
    display: grid;
    place-items: center;
    padding-left: 20px;
    opacity: 0.22;
  }
  .sh {
    background: linear-gradient(90deg, rgb(12 12 14 / 0.9), rgb(12 12 14 / 0.2) 80%);
  }
  .pick button:not(.on) .sh {
    background: linear-gradient(90deg, rgb(12 12 14 / 0.92), rgb(12 12 14 / 0.58) 80%);
  }
  .pick button:hover:not(.on) .sh {
    opacity: 0.8;
  }
  .tx {
    position: absolute;
    left: 36px;
    right: 60px;
    top: 0;
    bottom: 0;
    display: grid;
    align-content: center;
  }
  .tx b {
    font-size: 20px;
    font-weight: 700;
    line-height: 1.35;
  }
  .on .tx b {
    font-weight: 900;
  }
  .tx small {
    font-size: 14px;
    color: rgb(255 255 255 / 0.8);
  }
  em {
    position: absolute;
    right: -8px;
    bottom: 10px;
    font-style: normal;
    font-size: 14px;
    font-weight: 700;
  }
  .ck {
    position: absolute;
    right: 34px;
    top: 24px;
  }
  .pick button:has(em) .ck {
    top: 14px;
  }
  svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
  path {
    fill: none;
    stroke: #fff;
    stroke-width: 6px;
  }
  .pick button:focus-visible {
    outline: 0;
    box-shadow: inset 0 0 0 3px #fff;
  }
  h2 {
    font-size: 32px;
    font-weight: 900;
    line-height: 1.2;
    overflow-wrap: anywhere;
  }
  .by {
    margin: 4px 0 16px;
  }
  .parts {
    border-block: 1px solid var(--line);
  }
  .parts li + li {
    border-top: 1px solid var(--line);
  }
  .parts label {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.25fr) auto;
    align-items: center;
    gap: 12px;
    min-height: 52px;
    cursor: pointer;
  }
  .parts b {
    font-weight: 700;
  }
  .parts span {
    font-weight: 500;
  }
  input[role='switch'] {
    appearance: none;
    position: relative;
    width: 44px;
    height: 26px;
    margin: 0;
    border-radius: 13px;
    background: var(--fill-3);
    cursor: inherit;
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
  .vol {
    padding-top: 16px;
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 20px;
  }
  .dl {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-height: var(--ctl);
    padding: 0 calc(20px * var(--scale));
    border-radius: 99px;
    font-weight: 700;
    background: var(--fill-2);
  }
  .dl:hover {
    background: var(--fill-3);
  }
  .esc {
    margin-top: 24px;
    font-size: var(--t-sm);
    text-wrap: pretty;
  }
  footer {
    position: sticky;
    bottom: 0;
    z-index: 2;
    display: flex;
    align-items: center;
    gap: 12px 24px;
    min-height: 72px;
    padding: 10px 52px calc(10px + env(safe-area-inset-bottom));
    border-top: 1px solid var(--line);
    background: var(--bg);
  }
  footer > span {
    margin-left: auto;
  }
  .to {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .to button {
    min-height: var(--ctl);
    padding: 0 20px;
    border-radius: 99px;
    font-weight: 700;
  }
  .to button:hover {
    background: var(--fill);
  }
  .to [aria-pressed='true'] {
    background: #fff;
    color: #0c0c0f;
  }
  .drop {
    position: fixed;
    inset: 0;
    z-index: 9;
    display: grid;
    place-items: center;
    background: rgb(6 6 7 / 0.8);
    pointer-events: none;
  }
  .drop p {
    font-size: 28px;
    font-weight: 900;
  }
  @media (max-width: 1360px) {
    .cols {
      grid-template-columns: minmax(260px, 320px) minmax(0, 1fr);
      gap: 32px;
      padding-inline: 32px;
    }
    .info {
      grid-column: 2;
    }
    .edit .cols {
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    }
    .edit .info {
      grid-column: auto;
    }
    header,
    footer {
      padding-inline: 24px 32px;
    }
    .note {
      margin-inline: 32px;
    }
  }
  @media (max-width: 859px) {
    .cols,
    .edit .cols {
      grid-template-columns: minmax(0, 1fr);
      gap: 28px;
      padding: 12px 20px 32px;
    }
    .info,
    .edit .info {
      grid-column: 1;
    }
    .edit .see {
      position: static;
    }
    header {
      flex-wrap: wrap;
      gap: 4px 8px;
      padding: calc(8px + env(safe-area-inset-top)) 16px 0 8px;
      min-height: 0;
    }
    h1 {
      font-size: 24px;
    }
    .r {
      margin: 4px 0 0 4px;
      flex-basis: 100%;
      flex-wrap: wrap;
    }
    .edit .r {
      flex-basis: auto;
      margin: 0 0 0 auto;
    }
    .pick ul {
      position: relative;
      display: flex;
      overflow-x: auto;
      scrollbar-width: none;
      margin: 0 -20px;
      padding: 2px 20px;
      gap: 8px;
    }
    .pick li {
      flex: 0 0 min(76vw, 300px);
    }
    .pick button {
      height: 80px;
    }
    footer {
      flex-wrap: wrap;
      padding: 10px 20px calc(10px + env(safe-area-inset-bottom));
      gap: 4px 8px;
    }
    footer b {
      flex-basis: 100%;
      font-size: var(--t-sm);
    }
    footer > span {
      display: none;
    }
    .to {
      margin: 0 -10px;
    }
    .note {
      margin-inline: 20px;
    }
  }
</style>
