<script lang="ts">
  import { ArrowDown, ArrowLeft, Copy } from '@lucide/svelte';
  import { onMount, tick } from 'svelte';
  import { go } from '@/app/router.svelte';
  import {
    api,
    ApiFail,
    compute,
    extraHeaders,
    get,
    post,
    setToken,
    type AppSettings,
    type ComputeJob,
    type DownloadPlan,
    type HardwareInfo,
    type Lang,
    type ModelOptions,
    type PresetId,
    type Scenario,
  } from '@/lib/api';
  import { monitorFor, uses, wiringPatch, type EffectsBy, type Wiring } from '@/lib/audio/wiring';
  import { lang as language, LANGUAGES, t } from '@/lib/i18n';
  import { SCENES } from '@/lib/scene/scene';
  import { prefs } from '@/lib/state/prefs.svelte';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import Getting from '@/lib/ui/Getting.svelte';
  import MicWiring from '@/lib/ui/MicWiring.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import Logo from '@/lib/ui/Logo.svelte';
  import { PIN_MIN, pinOk } from '@/lib/ui/pin';
  import { bytes } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import { glide } from '@/lib/ui/motion';
  import { hostUrl } from '../settings/hostUrl';
  import { DEFAULT_FX } from '@/lib/ui/voice-fx/fx';
  import Choice from '../settings/Choice.svelte';
  import { copy } from '../settings/copy';
  import { devices } from '../settings/devices.svelte';
  import Meter from '../settings/Meter.svelte';
  import MicAccess from '../settings/MicAccess.svelte';
  import ModelFolder from '../settings/ModelFolder.svelte';
  import { mirror } from '../settings/mirror';
  import { blockText, picks, presetHint } from '../settings/options';
  import Pick from '../settings/Pick.svelte';
  import Qr from '../settings/Qr.svelte';
  import { errorText, type SettingsPatch } from '../settings/store.svelte';
  import Downloads from '../settings/Downloads.svelte';
  import { DEFAULT_LANGS, LANGS, sum, toGet } from '../settings/downloads';

  type Step = 'code' | 'scenario' | 'split' | 'owner' | 'model' | 'audio' | 'done';
  type Status = {
    setup_done: boolean;
    allowed: boolean;
    code: string | null;
    scenario: Scenario;
    library_path: string | null;
  };
  type Via = '' | 'host' | 'simple';
  type Place = 'here' | 'library' | 'other';
  type Local = PresetId | 'off';
  type Way = Local | 'simple';
  type Saved = {
    step: Step;
    scenario: Scenario;
    name: string;
    hadPin: boolean;
    /** Empty means the recommended way */
    way: Local | '';
    langs: Lang[];
    later: boolean;
    ids: string[];
    /** Split the work across several computers; otherwise everything runs on this one */
    split: boolean;
    songsAt: 'here' | 'other';
    workAt: Place;
    openLibrary: boolean;
    openWork: boolean;
    simple: boolean;
    output: string;
    mic: string;
    wiring: Wiring;
    effects: EffectsBy;
    setupCode: string;
  };
  const KEY = 'kara_setup',
    fresh: Saved = {
      step: 'scenario',
      scenario: 'personal',
      name: '',
      hadPin: false,
      way: '',
      langs: [...DEFAULT_LANGS],
      later: false,
      ids: [],
      split: false,
      songsAt: 'here',
      workAt: 'here',
      openLibrary: false,
      openWork: false,
      simple: false,
      output: '',
      mic: '',
      wiring: 'direct',
      effects: 'amp',
      setupCode: '',
    };
  const stored = (() => {
    try {
      return JSON.parse(sessionStorage.getItem(KEY) ?? 'null') as Saved | null;
    } catch {
      return null;
    }
  })();
  let d = $state<Saved>({ ...fresh, ...stored }),
    pin = $state(''),
    pinError = $state<string | null>(null),
    lost = $state(false),
    status = $state.raw<Status | null>(null),
    ready = $state(false),
    busy = $state(false),
    error = $state<string | null>(null),
    wrong = $state<string | null>(null),
    taken = $state(false);
  let hw = $state.raw<HardwareInfo | null>(null),
    hwFailed = $state(false),
    opt = $state.raw<ModelOptions | null>(null),
    plans = $state.raw<Partial<Record<Local, DownloadPlan>>>({}),
    planFailed = $state(false),
    sheet = $state(false),
    head = $state<HTMLElement>(),
    more = $state(false),
    view = $state<HTMLElement>();
  /** When there is unseen content at the bottom, hint next to the next step button. */
  const look = () => {
    more = document.documentElement.scrollHeight - innerHeight - scrollY > 40;
  };
  $effect(() => {
    if (!view) return;
    const o = new ResizeObserver(look);
    o.observe(view);
    look();
    return () => o.disconnect();
  });
  const steps = $derived<Step[]>([
      'scenario',
      'split',
      'owner',
      'model',
      ...(d.scenario === 'server' ? [] : ['audio' as const]),
    ]),
    at = $derived(steps.indexOf(d.step)),
    remote = $derived(!!status && !status.allowed),
    shared = $derived(d.scenario !== 'personal');
  /** Handing it to the library host only applies when songs are also stored there. */
  const songsAt = $derived(d.split ? d.songsAt : 'here'),
    workAt = $derived<Place>(
      !d.split || (d.workAt === 'library' && d.songsAt === 'here') ? 'here' : d.workAt,
    );
  /** Without a suitable GPU there is one more option: simple mode only. */
  const weak = $derived(!!hw && (hw.recommended_tier === 'light' || hw.recommended_tier === 'off')),
    via = $derived<Via>(workAt !== 'here' ? 'host' : weak && d.simple ? 'simple' : '');
  const chosen = $derived(
    opt?.presets.find((p) => (d.way ? p.id === d.way : p.recommended) && !p.blocked),
  );
  /**
   * No models are needed when handing off to another computer or using simple mode only, but
   * playback and search still need the tools.
   */
  const way = $derived<Local>(via ? 'off' : (chosen?.id ?? 'off')),
    plan = $derived(plans[way]),
    todo = $derived(toGet(plan?.items ?? [])),
    size = $derived(sum(todo)),
    space = $derived(plan?.free_bytes ?? Infinity),
    full = $derived(size > space);
  const total = (v: Local) => {
    const n = sum(toGet(plans[v]?.items ?? []));
    return n ? bytes(n) : '';
  };
  const ways = $derived<
    { value: Way; label: string; hint: string; tag?: string; blocked?: string | null }[]
  >([
    ...(opt?.presets ?? []).map((p) => ({
      value: p.id,
      label: t(`settings.models.${p.id}.l`),
      hint: presetHint(p),
      tag: [p.recommended ? t('settings.models.recommended') : '', total(p.id)]
        .filter(Boolean)
        .join('　'),
      blocked: p.blocked && blockText(p.blocked),
    })),
    ...(weak
      ? [
          {
            value: 'simple' as const,
            label: t('setup.model.simple'),
            hint: t('setup.model.simple_h'),
          },
        ]
      : []),
    {
      value: 'off',
      label: t('settings.models.off.l'),
      hint: t('settings.models.off.h'),
      tag: total('off'),
    },
  ]);
  /** Sizes and lists vary by language and are computed by the server. */
  let asked = 0;
  async function load(langs: Lang[]) {
    const mine = ++asked;
    planFailed = false;
    try {
      const o = opt ?? (await api.modelOptions()),
        ask = (v: Local, b: Parameters<typeof api.modelPlan>[0]) =>
          api.modelPlan({ ...b, languages: langs }).then((x) => [v, x] as const);
      const all = await Promise.all([
        ...o.presets
          .filter((p) => !p.blocked)
          .map((p) =>
            ask(p.id, { tier: p.tier, overrides: p.overrides, split_backing: p.split_backing }),
          ),
        ask('off', { tier: 'off', overrides: {} }),
      ]);
      if (mine === asked) {
        opt = o;
        plans = Object.fromEntries(all);
      }
    } catch {
      if (mine === asked) {
        plans = {};
        planFailed = true;
      }
    }
  }
  /** Another disk has other free space. */
  function moved() {
    void detect();
    void load([...d.langs]);
  }
  type Host = { addr: string; code: string; addrError: string | null; codeError: string | null };
  const blank = (): Host => ({ addr: '', code: '', addrError: null, codeError: null });
  let hosts = $state({ library: blank(), work: blank() }),
    paired = $state<string[]>([]),
    pairFailed = $state(false),
    songs = $state<number | null>(null);
  /**
   * Pairing has to wait until the account is created, so only the format is checked here. Leaving
   * both fields empty means connecting later.
   */
  function hostOk(h: Host, used: boolean) {
    h.addrError = h.codeError = null;
    if (!used || (!h.addr.trim() && !h.code.trim())) return true;
    const u = hostUrl(h.addr);
    h.addrError = 'error' in u ? t(`settings.compute.url_${u.error}`) : null;
    h.codeError = /^\d{6}$/.test(h.code.trim()) ? null : t('settings.compute.code_bad');
    return !h.addrError && !h.codeError;
  }
  async function join(h: Host, jobs: ComputeJob[]) {
    const u = hostUrl(h.addr);
    if (!h.addr.trim() || 'error' in u) return;
    try {
      paired.push((await compute.pair(u.url, h.code.trim(), jobs)).name);
    } catch {
      pairFailed = true;
    }
  }
  const native = $derived(
      d.scenario === 'friends'
        ? false
        : d.scenario === 'console' || d.scenario === 'party'
          ? !!session.info?.native_audio || status?.scenario !== 'console'
          : !!session.info?.native_audio && status?.scenario === 'personal',
    ),
    web = $derived(
      devices.access === 'granted' ? devices.webId(d.mic || devices.inputs[0]?.id) : null,
    );
  const urls = $derived(
      [...(session.info?.secure_urls ?? []), ...(session.info?.urls ?? [])].filter(
        (u) => !u.includes('//localhost'),
      ),
    ),
    phoneUrl = $derived(
      (session.info?.urls.find((u) => !u.includes('//localhost')) ?? urls[0] ?? '') +
        (room.room?.code ? `/r/${room.room.code}` : ''),
    );

  $effect(() => {
    const s = { ...$state.snapshot(d), hadPin: d.hadPin || !!pin };
    try {
      sessionStorage.setItem(KEY, JSON.stringify(s));
    } catch {
      /* When it cannot be saved, reloading starts over from the beginning. */
    }
  });
  onMount(async () => {
    if (session.info?.setup_done) {
      if (d.step !== 'done') go('/', true);
      else await count();
      ready = true;
      return;
    }
    if (d.step === 'done') d.step = 'scenario';
    if (d.setupCode) extraHeaders['x-setup-code'] = d.setupCode;
    status = await get<Status>('/setup').catch(() => null);
    if (remote && !(d.setupCode && (await check()))) d.step = 'code';
    else if (d.step === 'code') d.step = 'scenario';
    // The PIN is not written to browser storage, so it must be entered again after a reload.
    if (d.hadPin && steps.indexOf(d.step) > 1) {
      d.step = 'owner';
      lost = true;
    }
    ready = true;
  });
  $effect(() => {
    if (
      ready &&
      (d.step === 'model' || d.step === 'owner' || d.step === 'split') &&
      !hw &&
      !hwFailed
    )
      detect();
  });
  $effect(() => {
    if (ready && d.step === 'model') load([...d.langs]);
  });
  $effect(() => {
    if (d.step === 'audio' && ready) prepare(native);
  });
  async function prepare(n: boolean) {
    await devices.load(n);
    if (n && devices.failed) await devices.load(false);
  }
  // Select the default microphone as soon as permission is granted so the level meter responds
  // right away; leave it alone once the user has changed it.
  let picked = !!stored?.mic;
  $effect(() => {
    if (d.step !== 'audio' || picked || (!devices.native && devices.access !== 'granted')) return;
    const first = devices.inputs.find((x) => x.isDefault) ?? devices.inputs[0];
    if (first) {
      picked = true;
      d.mic = first.id;
    }
  });
  let detecting = false;
  async function detect() {
    if (detecting) return;
    detecting = true;
    hwFailed = false;
    try {
      hw = await api.hardware();
    } catch {
      hwFailed = true;
    }
    detecting = false;
  }

  async function check() {
    extraHeaders['x-setup-code'] = d.setupCode.trim().toUpperCase();
    wrong = null;
    try {
      hw = await api.hardware();
      return true;
    } catch (e) {
      const c = e instanceof ApiFail ? e.code : 'internal';
      if (c === 'forbidden' || c === 'unauthorized') {
        wrong = t('setup.code.wrong');
        return false;
      }
      if (c === 'rate_limited') {
        wrong = t('setup.code.many');
        return false;
      }
      if (c === 'offline') {
        wrong = t('error.offline');
        return false;
      }
      return true;
    }
  }
  async function enter() {
    if (!d.setupCode.trim() || busy) return;
    busy = true;
    if (await check()) await show('scenario');
    busy = false;
  }
  async function show(s: Step) {
    d.step = s;
    error = null;
    await tick();
    scrollTo(0, 0);
    head?.focus({ preventScroll: true });
  }
  function next() {
    if (d.step === 'owner') {
      pinError = (pin || remote) && !pinOk(pin) ? t('profile.login.pin_bad', { n: PIN_MIN }) : null;
      if (pinError) return;
      lost = false;
      d.hadPin = !!pin;
    }
    if (d.step === 'split') {
      const a = hostOk(hosts.library, songsAt === 'other'),
        b = hostOk(hosts.work, workAt === 'other');
      if (!a || !b) return;
    }
    if (d.step === 'model') {
      d.ids = [];
      if (!d.later && !full && todo.length) {
        sheet = true;
        return;
      }
    }
    onward();
  }
  function onward() {
    const to = steps[at + 1];
    if (to) show(to);
    else finish();
  }
  /**
   * When setting up again the library may already have songs; the text and primary button on the
   * finish page depend on this.
   */
  const count = () =>
    api.songs({ limit: 1 }).then(
      (r) => {
        songs = r.total;
      },
      () => {},
    );
  const back = () => {
    const to = steps[at - 1];
    if (to) show(to);
  };
  /** After the account is created the server may reopen the port, so retry on a brief failure. */
  async function again<T>(f: () => Promise<T>): Promise<T> {
    for (let i = 0; ; i++) {
      try {
        return await f();
      } catch (e) {
        if (i >= 5 || !(e instanceof ApiFail) || e.code !== 'offline') throw e;
        await new Promise((r) => setTimeout(r, 400 * (i + 1)));
      }
    }
  }
  async function finish(audio = true) {
    if (busy) return;
    busy = true;
    error = null;
    try {
      // The server reads setup_code; the contract does not list this field name.
      const how = way === 'off' || !chosen ? null : picks(chosen, hw);
      const r = await post<{ token: string; settings: AppSettings }>('/setup', {
        scenario: d.scenario,
        owner: { name: d.name.trim() || t('setup.owner.name_default'), pin: pin || undefined },
        tier: via === 'simple' || (!via && d.way === 'off') ? 'off' : 'auto',
        ...how,
        languages: $state.snapshot(d.langs),
        setup_code: d.setupCode || undefined,
      });
      delete extraHeaders['x-setup-code'];
      setToken(r.token);
      pin = '';
      d.hadPin = false;
      d.setupCode = '';
      await again(async () => {
        await session.load();
        if (session.failed) throw new ApiFail({ code: 'offline', message: '', retryable: true });
      });
    } catch (e) {
      busy = false;
      if (e instanceof ApiFail && e.code === 'conflict') {
        taken = true;
        return;
      }
      error = errorText(e);
      return;
    }
    try {
      if (audio && d.scenario !== 'server') {
        // Only after setup finishes is it known whether the host or the browser captures audio;
        // when that differs from what was listed earlier, switch to the device with the same name.
        let input = uses(d.wiring).mic ? devices.inputs.find((x) => x.id === d.mic) : undefined,
          out = devices.outputs.find((x) => x.id === d.output);
        const now = !!session.info?.native_audio;
        if (now !== devices.native && (input || out)) {
          await devices.load(now);
          if (input) input = devices.match(input.name, true);
          if (out) out = devices.match(out.name, false);
        }
        const w = wiringPatch(
            d.wiring,
            { features: session.info?.features ?? { microphone: true } },
            now,
          ),
          p: SettingsPatch = {
            ...w,
            audio: {
              ...w.audio,
              ...(uses(d.wiring).effects ? { monitor: monitorFor(d.effects) } : {}),
              output_device: out?.id ?? null,
              mics: input
                ? Array.from(
                    { length: d.wiring === 'channels' ? Math.min(2, input.channels) : 1 },
                    (_, i) => ({
                      id: `mic-${i + 1}`,
                      device_id: input.id,
                      channel: i,
                      label: t('settings.audio.mic_n', { n: i + 1 }),
                      gain_db: 0,
                      fx: DEFAULT_FX,
                      enabled: true,
                      profile_id: null,
                    }),
                  )
                : [],
            },
          };
        const s = await again(() => api.patchSettings(p));
        if (!devices.native) mirror(s.audio);
        if (p.features) await session.reload();
      }
      if (via === 'simple') await again(() => api.patchSettings({ import: { mode: 'simple' } }));
      if (songsAt === 'other')
        await join(hosts.library, workAt === 'library' ? ['library', 'process'] : ['library']);
      if (workAt === 'other') await join(hosts.work, ['process']);
      if (d.split && (d.openLibrary || d.openWork))
        await again(() =>
          compute.patchShare({ enabled: true, library: d.openLibrary, process: d.openWork }),
        );
      if (d.ids.length) {
        await again(() => api.installModels($state.snapshot(d.ids)));
      }
    } catch {
      toast(t('setup.partial'), 'bad');
    }
    await count();
    busy = false;
    await show('done');
  }
  const leave = (to: string) => {
    try {
      sessionStorage.removeItem(KEY);
    } catch {
      /* Ignore */
    }
    go(to, true);
  };
  function lang(l: Lang) {
    const has = d.langs.includes(l);
    if (has && d.langs.length === 1) return;
    d.langs = LANGS.filter((x) => (x === l ? !has : d.langs.includes(x)));
  }
  function onkeydown(e: KeyboardEvent) {
    if (
      e.key !== 'Enter' ||
      e.isComposing ||
      e.defaultPrevented ||
      busy ||
      !ready ||
      d.step === 'done' ||
      taken ||
      sheet
    )
      return;
    const el = e.target as HTMLElement;
    if (el.closest('button, a, select, summary')) return;
    e.preventDefault();
    if (d.step === 'code') enter();
    else next();
  }
</script>

<svelte:head><title>{t('setup.title')}</title></svelte:head>
<svelte:window onscroll={look} onresize={look} {onkeydown} />

{#snippet title(text: string, hint: string)}<h1 tabindex="-1" bind:this={head}>{text}</h1>
  <p class="hint">{hint}</p>{/snippet}

{#snippet address(h: Host)}<div class="narrow">
    <Field
      label={t('settings.compute.url')}
      placeholder={t('settings.compute.url_ph')}
      hint={t('setup.split.where')}
      inputmode="url"
      autocapitalize="off"
      autocomplete="off"
      spellcheck="false"
      error={h.addrError}
      bind:value={h.addr}
    /><Field
      label={t('settings.compute.code')}
      placeholder="000000"
      inputmode="numeric"
      maxlength={6}
      autocomplete="off"
      hint={t('setup.split.later')}
      error={h.codeError}
      bind:value={h.code}
    />
  </div>{/snippet}

<main>
  {#if !ready}<p class="dim" role="status">{t('common.loading')}</p>
  {:else if taken}{@render title(t('setup.taken'), t('setup.taken_hint'))}
    <div>
      <Button
        variant="primary"
        onclick={() => {
          try {
            sessionStorage.removeItem(KEY);
          } catch {
            /* Ignore */
          }
          location.href = '/login';
        }}
      >
        {t('common.sign_in')}
      </Button>
    </div>
  {:else}
    {#if at >= 0}<header>
        <IconButton label={t('setup.back')} disabled={at === 0 || busy} onclick={back}>
          <ArrowLeft />
        </IconButton>
        <ol aria-label={t('setup.step', { n: at + 1, total: steps.length })}>
          {#each steps as s, i (s)}<li class={{ on: i <= at }}></li>{/each}
        </ol>
        <span class="num dim">{at + 1} / {steps.length}</span>
      </header>{/if}

    {#key d.step}<div class="body" bind:this={view}>
        {#if at === 0 || d.step === 'code'}<div class="logo">
            <Logo size={30} word /><Pick
              label={t('settings.items.language.l')}
              value={language()}
              options={LANGUAGES.map((x) => ({ value: x.id, label: x.name }))}
              onchange={(v) => prefs.setLanguage(v)}
            />
          </div>{/if}
        {#if d.step === 'code'}
          {@render title(t('setup.code.title'), t('setup.code.hint'))}
          <div class="narrow code">
            <Field
              label={t('setup.code.label')}
              bind:value={d.setupCode}
              error={wrong}
              maxlength={12}
              autocapitalize="characters"
              autocomplete="one-time-code"
              spellcheck="false"
            /><Button variant="primary" {busy} disabled={!d.setupCode.trim()} onclick={enter}>
              {t('setup.code.go')}
            </Button>
          </div>
        {:else if d.step === 'scenario'}
          {@render title(t('setup.scenario.title'), t('setup.scenario.hint'))}
          <div class="big five">
            <Choice
              label={t('setup.scenario.title')}
              value={d.scenario}
              options={SCENES.map((v) => ({
                value: v,
                label: t(`scene.name.${v}`),
                hint: t(`scene.about.${v}`),
              }))}
              onchange={(v) => (d.scenario = v)}
            >
              {#snippet extra(v)}<small class="need">
                  <span>{t('setup.scenario.needs')}</span>{t(`scene.needs.${v}`)}
                </small>{/snippet}
            </Choice>
          </div>
          {#if status?.code && urls.length}<details>
              <summary>{t('setup.code.other')}</summary>
              <p class="dim">{t('setup.code.other_hint', { url: urls[0], code: status.code })}</p>
            </details>{/if}
        {:else if d.step === 'split'}
          {@render title(t('setup.split.title'), t('setup.split.hint'))}
          <div class="big">
            <Choice
              label={t('setup.split.title')}
              value={d.split ? 'split' : 'one'}
              options={(['one', 'split'] as const).map((v) => ({
                value: v,
                label: t(`setup.split.${v}.l`),
                hint: t(`setup.split.${v}.h`),
              }))}
              onchange={(v) => (d.split = v === 'split')}
            />
          </div>
          {#if d.split}
            <section class="job">
              <h2>{t('setup.split.songs')}</h2>
              <Segmented
                label={t('setup.split.songs')}
                value={d.songsAt}
                options={(['here', 'other'] as const).map((v) => ({
                  value: v,
                  label: t(`setup.split.${v}`),
                }))}
                onchange={(v) => (d.songsAt = v)}
              />
              <p class="hint small">{t(`setup.split.songs_${songsAt}`)}</p>
              {#if songsAt === 'other'}{@render address(hosts.library)}{/if}
            </section>
            <section class="job">
              <h2>{t('setup.split.work')}</h2>
              <Segmented
                label={t('setup.split.work')}
                value={workAt}
                options={(d.songsAt === 'other'
                  ? (['here', 'library', 'other'] as Place[])
                  : (['here', 'other'] as Place[])
                ).map((v) => ({ value: v, label: t(`setup.split.${v}`) }))}
                onchange={(v) => (d.workAt = v)}
              />
              <p class="hint small">{t(`setup.split.work_${workAt}`)}</p>
              {#if weak && workAt === 'here'}<p class="warn">
                  {t('setup.split.weak')}
                </p>{/if}{#if workAt === 'other'}{@render address(hosts.work)}{/if}
            </section>
            <section class="job">
              <h2>{t('setup.split.open')}</h2>
              <Toggle
                bind:checked={d.openLibrary}
                label={t('settings.items.share_library.l')}
                hint={t('settings.items.share_library.h')}
              /><Toggle
                bind:checked={d.openWork}
                label={t('settings.items.share_process.l')}
                hint={t('settings.items.share_process.h')}
              />
            </section>
          {/if}
        {:else if d.step === 'owner'}
          {@render title(t('setup.owner.title'), t('setup.owner.hint'))}
          <div class="narrow">
            <Field
              label={t('setup.owner.name')}
              placeholder={t('setup.owner.name_default')}
              maxlength={24}
              autocomplete="nickname"
              bind:value={d.name}
            /><Field
              label={remote ? t('setup.owner.pin_need') : t('setup.owner.pin')}
              type="password"
              inputmode="numeric"
              autocomplete="new-password"
              maxlength={32}
              hint={lost
                ? t('setup.owner.again')
                : remote
                  ? t('setup.owner.pin_remote')
                  : shared
                    ? t('setup.owner.pin_shared')
                    : t('setup.owner.pin_personal')}
              error={pinError}
              bind:value={pin}
            />
          </div>
        {:else if d.step === 'model'}
          {@render title(
            t(via === 'host' ? 'setup.model.title_away' : 'setup.model.title'),
            t(via === 'host' ? 'setup.model.hint_away' : 'setup.model.hint'),
          )}
          <p class="hw num" role="status">
            {#if hw}<span>
                {hw.gpus[0]
                  ? t('setup.model.gpu', {
                      name: hw.gpus[0].name,
                      gb: Math.round(hw.gpus[0].vram_total_mb / 1024),
                    })
                  : t('setup.model.nogpu')}
              </span><span>{t('setup.model.ram', { n: Math.round(hw.ram_mb / 1024) })}</span><span>
                {t('setup.model.disk', { n: Math.round(hw.disk_free_gb * 1.073741824) })}
              </span>{:else if hwFailed}{t('setup.model.failed')}{:else}{t(
                'setup.model.detecting',
              )}{/if}
          </p>
          {#if via === 'host'}<p class="hint">
              {t('setup.model.away')}
            </p>{:else}{#if opt || planFailed}<Choice
                label={t('setup.model.title')}
                value={(via || (d.way === 'off' || !chosen ? 'off' : chosen.id)) as Way}
                options={ways}
                onchange={(v) => {
                  d.simple = v === 'simple';
                  d.way = v === 'simple' ? '' : v;
                }}
              />{:else}<p class="dim">{t('common.loading')}</p>{/if}{/if}
          {#if !via && way !== 'off'}<section>
              <h2>{t('setup.model.langs')}</h2>
              <p class="hint small">{t('setup.model.langs_hint')}</p>
              <div class="chips">
                {#each LANGS as l (l)}<Button
                    pressed={d.langs.includes(l)}
                    variant={d.langs.includes(l) ? 'soft' : 'ghost'}
                    onclick={() => lang(l)}
                  >
                    {t(`common.lang.${l}`)}
                  </Button>{/each}
              </div>
            </section>{/if}
          {#if !via && way !== 'off'}<section>
              <h2>{t('settings.items.model_folder.l')}</h2>
              <p class="hint small">{t('settings.items.model_folder.h')}</p>
              <ModelFolder onmoved={moved} />
            </section>{/if}
          {#if planFailed}<p class="warn">
              {t('setup.model.plan_failed')}
              <Button onclick={() => load([...d.langs])}>{t('common.retry')}</Button>
            </p>
          {:else if todo.length}<section>
              <h2>{t('setup.model.when')}</h2>
              {#if full}<p class="warn">
                  {t('setup.model.nospace', { free: bytes(space), need: bytes(size) })}
                </p>{/if}
              <div class="when">
                <label>
                  <input
                    type="radio"
                    name="when"
                    checked={!d.later && !full}
                    disabled={full}
                    onchange={() => (d.later = false)}
                  /><span>
                    {t('setup.model.now', { size: bytes(size) })}<small>
                      {t('setup.model.now_hint')}
                    </small>
                  </span>
                </label><label>
                  <input
                    type="radio"
                    name="when"
                    checked={d.later || full}
                    onchange={() => (d.later = true)}
                  /><span>
                    {t('setup.model.later')}<small>{t('setup.model.later_hint')}</small>
                  </span>
                </label>
              </div>
            </section>{/if}
        {:else if d.step === 'audio'}
          {@render title(t('setup.audio.title'), t('setup.audio.hint'))}
          <div class="wire">
            <h2>{t('wiring.title')}</h2>
            <MicWiring value={d.wiring} onchange={(v) => (d.wiring = v)} />
          </div>
          <div class="narrow">
            {#if uses(d.wiring).effects}<div class="f">
                <b>{t('settings.items.wiring_fx.l')}</b><Segmented
                  label={t('settings.items.wiring_fx.l')}
                  value={d.effects}
                  options={(['amp', 'keyup'] as EffectsBy[]).map((v) => ({
                    value: v,
                    label: t(`wiring.effects.${v}`),
                  }))}
                  onchange={(v) => (d.effects = v)}
                /><small class="dim">{t('settings.items.wiring_fx.h')}</small>
              </div>{/if}
            {#if d.wiring === 'room'}<p class="dim">{t('wiring.phone')}</p>{/if}
            {#if uses(d.wiring).mic}<MicAccess />
              <div class="f">
                <b>{t('setup.audio.mic')}</b><Pick
                  label={t('setup.audio.mic')}
                  value={d.mic}
                  options={[
                    { value: '', label: t('setup.audio.no_mic') },
                    ...devices.inputs.map((x) => ({
                      value: x.id,
                      label: x.host
                        ? `${x.name}${t('common.sep.open')}${x.host}${t('common.sep.close')}`
                        : x.name,
                    })),
                  ]}
                  onchange={(v) => {
                    picked = true;
                    d.mic = v;
                  }}
                />{#if d.mic && web}{#key web}<Meter
                      device={web}
                    />{/key}{:else if d.mic && devices.native}<small class="dim">
                    {t('settings.audio.no_level')}
                  </small>{/if}
              </div>{/if}
            <div class="f">
              <b>{t('setup.audio.output')}</b><Pick
                label={t('setup.audio.output')}
                value={d.output}
                options={[
                  { value: '', label: t('settings.audio.device_default') },
                  ...devices.outputs
                    .filter((x) => x.id !== 'default')
                    .map((x) => ({
                      value: x.id,
                      label: x.host
                        ? `${x.name}${t('common.sep.open')}${x.host}${t('common.sep.close')}`
                        : x.name,
                    })),
                ]}
                onchange={(v) => (d.output = v)}
              />
            </div>
          </div>
        {:else}
          {@render title(
            t('setup.done.title'),
            songs === null
              ? t('setup.done.hint_local')
              : songs
                ? t('setup.done.hint_songs', { n: songs })
                : t('setup.done.hint_first'),
          )}
          {#if urls.length}<div class="qr">
              <Qr text={phoneUrl} size={220} />
              <div>
                <p>{t('setup.done.hint')}</p>
                <p class="dim">{t('setup.done.url')}</p>
                <p class="url num">{phoneUrl}</p>
                <Button onclick={() => copy(phoneUrl)}>
                  <Copy size={18} />{t('settings.copy')}
                </Button>
              </div>
            </div>{/if}
          {#each paired as name (name)}<p class="ok">
              {t('settings.compute.paired', { name })}
            </p>{/each}{#if d.split && (d.openLibrary || d.openWork)}<p>
              {t('setup.done.open')}
              <a
                href="/settings/share?f=share_code"
                onclick={(e) => {
                  e.preventDefault();
                  leave('/settings/share?f=share_code');
                }}
              >
                {t('settings.section.share')}
              </a>
            </p>{/if}{#if pairFailed}<p class="warn">
              {t('setup.done.pair_failed')}
              <a
                href="/settings/share"
                onclick={(e) => {
                  e.preventDefault();
                  leave('/settings/share');
                }}
              >
                {t('settings.section.share')}
              </a>
            </p>{/if}
          {#if d.ids.length}<Getting ids={d.ids} onleave={leave} />{/if}
          <div class="end">
            {#if songs}<Button variant="primary" onclick={() => leave('/')}>
                {t('setup.done.songs')}
              </Button><Button onclick={() => leave('/import')}>
                {t('setup.done.import')}
              </Button>{:else}<Button variant="primary" onclick={() => leave('/import')}>
                {t('setup.done.import')}
              </Button><Button onclick={() => leave('/')}>
                {t('setup.done.songs')}
              </Button>{/if}{#if d.scenario === 'friends'}<Button onclick={() => leave('/room')}>
                {t('link.friends.to_room')}
              </Button>{/if}
          </div>
        {/if}
      </div>{/key}

    {#if at >= 0}<footer>
        {#if more}<span class="more">
            <Button
              variant="ghost"
              onclick={() => scrollBy({ top: innerHeight * 0.6, behavior: glide() })}
            >
              <ArrowDown size={20} />{t('setup.more')}
            </Button>
          </span>{/if}{#if error}<p class="err" role="alert">
            {t('setup.failed')}{t('common.sep.colon')}{error}
          </p>{/if}
        {#if d.step === 'audio'}<Button
            variant="ghost"
            disabled={busy}
            onclick={() => finish(false)}
          >
            {t('setup.skip')}
          </Button>{/if}
        <Button variant="primary" {busy} onclick={next}>
          {busy ? t('setup.busy') : steps[at + 1] ? t('setup.next') : t('setup.finish')}
        </Button>
      </footer>{/if}
  {/if}
</main>
<Downloads
  bind:open={sheet}
  items={plan?.items ?? []}
  languages={via || way === 'off' ? [] : d.langs}
  free={space}
  note={t('settings.dl.after_setup')}
  onyes={(ids) => {
    d.ids = ids;
    onward();
  }}
/>

<style>
  main {
    min-height: 100dvh;
    max-width: 760px;
    margin: 0 auto;
    padding: calc(28px + env(safe-area-inset-top)) 20px 0;
    display: flex;
    flex-direction: column;
  }
  .body {
    flex: 1;
    padding: clamp(20px, 6vh, 64px) 0 40px;
    display: grid;
    gap: 14px;
    align-content: start;
    animation: in 0.28s var(--ease);
  }
  @keyframes in {
    from {
      transform: translateX(14px);
    }
  }
  header {
    display: grid;
    grid-template-columns: auto 1fr auto;
    align-items: center;
    gap: 14px;
    margin-left: -10px;
  }
  ol {
    display: flex;
    gap: 6px;
  }
  ol li {
    flex: 1;
    height: 4px;
    border-radius: 2px;
    background: var(--fill-2);
    transition: background 0.25s;
  }
  ol .on {
    background: var(--accent);
  }
  .logo {
    display: flex;
    align-items: center;
    gap: 14px;
    justify-content: space-between;
    margin-bottom: 14px;
  }
  .more {
    margin-right: auto;
  }
  h1 {
    font-size: clamp(28px, 4.4vw, 40px);
    outline: 0;
  }
  h2 {
    font-size: var(--t-lg);
  }
  .hint,
  .warn {
    text-wrap: pretty;
  }
  .hint {
    color: var(--ink-2);
    max-width: 56ch;
    margin-bottom: 10px;
  }
  .small {
    font-size: var(--t-xs);
    margin: 2px 0 8px;
  }
  .big {
    font-size: 18px;
  }
  .big :global(b) {
    font-size: 20px;
  }
  .big :global(small) {
    font-size: 16px;
  }
  .big :global(label) {
    padding-block: 18px;
  }
  .need {
    color: var(--ink) !important;
    margin-top: 6px;
  }
  .need span {
    color: var(--ink-2);
    margin-right: 10px;
  }
  .five :global(label) {
    padding-block: 9px;
  }
  .five .need {
    margin-top: 0;
  }
  .wire {
    display: grid;
    gap: 6px;
    margin-bottom: 10px;
  }
  .wire > :global([role='radiogroup']) {
    margin: 0;
  }
  .narrow {
    display: grid;
    gap: 24px;
    max-width: 460px;
  }
  .code {
    justify-items: start;
  }
  .code > :global(div) {
    width: 100%;
  }
  .code :global(input) {
    font-size: 24px;
    font-weight: 700;
    letter-spacing: 0.14em;
    text-transform: uppercase;
  }
  .f {
    display: grid;
    gap: 10px;
    justify-items: start;
  }
  .f > :global(.m) {
    width: 100%;
  }
  .f b {
    font-weight: 700;
  }
  details p {
    padding: 8px 0;
  }
  summary {
    cursor: pointer;
    color: var(--ink-2);
    min-height: 44px;
    display: flex;
    align-items: center;
    text-decoration: underline;
    text-underline-offset: 4px;
  }
  .job {
    display: grid;
    gap: 10px;
    justify-items: start;
  }
  .job > :global(.narrow) {
    width: 100%;
  }
  .job > :global(label),
  .job > :global(.row) {
    width: 100%;
  }
  .job .small {
    margin: 0;
  }
  .hw {
    font-weight: 700;
    display: flex;
    flex-wrap: wrap;
    gap: 2px 18px;
  }
  section {
    margin-top: 18px;
    padding-top: 22px;
    border-top: 1px solid var(--line);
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
  .ok {
    color: var(--good);
  }
  .warn {
    color: var(--warn);
    margin-top: 6px;
    max-width: 60ch;
  }
  .when {
    display: grid;
    margin-top: 6px;
  }
  .when label {
    display: flex;
    gap: 14px;
    padding: 10px 0;
    cursor: pointer;
  }
  .when input {
    appearance: none;
    flex: none;
    width: 22px;
    height: 22px;
    margin: 1px 0 0;
    border-radius: 50%;
    border: 2px solid var(--ink-3);
  }
  .when input:checked {
    border: 7px solid var(--accent);
  }
  .when input:disabled {
    opacity: 0.4;
  }
  .when small {
    display: block;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .qr {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 28px;
    margin: 8px 0 14px;
  }
  .url {
    font-size: 22px;
    font-weight: 700;
    overflow-wrap: anywhere;
    margin: 2px 0 14px;
  }
  .end {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin-top: 14px;
  }
  footer {
    position: sticky;
    bottom: 0;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    padding: 16px 0 calc(20px + env(safe-area-inset-bottom));
    background: linear-gradient(transparent, var(--bg) 26%);
  }
  .err {
    flex: 1 1 100%;
    color: var(--bad);
  }
  @media (min-width: 2200px) {
    main {
      zoom: 1.6;
      min-height: calc(100dvh / 1.6);
    }
  }
  /* Phone held in landscape: three uses per row, so they can be compared without scrolling. */
  @media (min-width: 620px) and (max-height: 520px) {
    main {
      max-width: 1000px;
      padding: calc(8px + env(safe-area-inset-top)) max(20px, env(safe-area-inset-right)) 0
        max(20px, env(safe-area-inset-left));
    }
    .body {
      position: relative;
      padding: 8px 0 12px;
      gap: 6px;
    }
    .logo {
      position: absolute;
      right: 0;
      top: 14px;
      margin: 0;
    }
    h1 {
      font-size: 26px;
    }
    .hint {
      margin-bottom: 4px;
    }
    .big :global([role='radiogroup']) {
      grid-template-columns: repeat(3, minmax(0, 1fr));
    }
    .big {
      font-size: 16px;
    }
    .big :global(b) {
      font-size: 17px;
    }
    .big :global(small) {
      font-size: 14px;
    }
    .big :global(label) {
      padding-block: 12px;
      gap: 10px;
    }
    footer {
      padding: 10px 0 calc(10px + env(safe-area-inset-bottom));
    }
  }
  @media (max-width: 759px) {
    footer > :global(button) {
      flex: 1;
    }
    .end > :global(button) {
      flex: 1 1 100%;
    }
  }
</style>
