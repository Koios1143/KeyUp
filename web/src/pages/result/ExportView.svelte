<script lang="ts">
  import { ChevronDown, Download, Pause, Play, RotateCcw, Share2, Volume2, VolumeX, X } from '@lucide/svelte';
  import { onMount, untrack } from 'svelte';
  import { api, fileUrl, type Chart } from '@/lib/api';
  import { errorText } from '@/lib/api/error';
  import { ApiFail } from '@/lib/api/client';
  import type { TakeFormat } from '@/lib/api/types/TakeFormat';
  import { t } from '@/lib/i18n';
  import { prefs } from '@/lib/state/prefs.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import { blocked, ExportFail, exportVideo, tidy, type Blocked, type FailCode, type Progress, type Result } from '@/lib/take/export';
  import { aborted, getFile } from '@/lib/take/files';
  import { loadPics, Painter, sceneOf, type Frame, type Scene } from '@/lib/take/paint';
  import type { TakeSession } from '@/lib/take/session.svelte';
  import { MAX_DELAY, MAX_LEVEL, MAX_VOICE, toMix } from '@/lib/take/settings';
  import { fileName, sizeOf } from '@/lib/take/timing';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { clock } from '@/lib/ui/format';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import { PRESETS } from '@/lib/ui/voice-fx/fx';
  import { JUDGES, videoSync } from './preview';
  import Confirm from '../settings/Confirm.svelte';
  import Pick from '../settings/Pick.svelte';

  /** 匯出影片：左邊是和成品相同的預覽，右邊是設定。手機改為上下排列。 */
  let { session, chart: given, onclose }: { session: TakeSession; chart: Chart | null; onclose: () => void } = $props();
  const s = untrack(() => session), { take, id, player, rate } = s, song = take.song!, me = take.performances.find((p) => p.id === id) ?? take.performances[0];
  const look = $derived(s.choices.look), levels = $derived(s.choices.levels), end = $derived(s.seconds ? s.seconds * 1000 * rate : song.duration_ms), size = $derived(sizeOf(look.shape, look.res));
  const singers = take.voices.map((v) => { const p = take.performances.find((x) => x.id === v.performance_id), profile = take.profiles.find((x) => x.id === p?.profile_id) ?? null; const c = untrack(() => s.voice(v.performance_id)); return { id: v.performance_id, more: take.voices.length < 3 || c.delay !== 0 || c.fx !== 'same', profile, name: profile?.name ?? t('profile.guest') }; }), names = take.performances.map((p) => take.profiles.find((x) => x.id === p.profile_id)?.name ?? t('profile.guest'));
  let el = $state<HTMLDialogElement>(), room = $state<HTMLDivElement>(), canvas = $state<HTMLCanvasElement>(), video = $state<HTMLVideoElement>(), W = $state(0), H = $state(0), ratio = $state<number | null>(null), pos = $state(0), scene: Scene | null = null, pics: Awaited<ReturnType<typeof loadPics>> | null = null, painter = $state.raw<Painter | null>(null), dirty = true, fitted = false;
  let why = $state<Blocked | null>(null), checking = $state(true), busy = $state.raw<Progress | null>(null), result = $state.raw<Result | null>(null), url = $state(''), error = $state<string | null>(null), askStop = $state(false), stop: AbortController | null = null, sound = $state<{ format: TakeFormat; n: number } | null>(null), soundStop: AbortController | null = null, gone = false;

  // ── 預覽 ──
  const box = $derived.by(() => { const [w, h] = size, k = Math.min(W / w, H / h); return { w: Math.floor(w * k), h: Math.floor(h * k) }; });
  onMount(() => {
    el?.showModal(); el?.focus(); player.load(); void tidy(); pos = player.position; const o = new ResizeObserver(() => { W = room!.clientWidth; H = room!.clientHeight; }); o.observe(room!); void prepare(); let raf = 0; const tick = () => { raf = requestAnimationFrame(tick); frame(); }; raf = requestAnimationFrame(tick);
    return () => { gone = true; cancelAnimationFrame(raf); o.disconnect(); stop?.abort(); soundStop?.abort(); player.pause(); painter?.dispose(); if (video) { video.removeAttribute('src'); video.load(); } drop(); };
  });
  async function prepare() {
    const [chart] = await Promise.all([given ?? api.chart(song.id).catch(() => null), s.loadTraces()]); const words = { next: t('take.next'), together: t('take.together'), average: t('take.average'), judges: Object.fromEntries(JUDGES.judge.map((x) => [x, t(`stage.judge.${x}`)])), techniques: Object.fromEntries(JUDGES.technique.map((x) => [x, t(`stage.technique.${x}`)])) } as Scene['words'];
    scene = sceneOf({ take, id, song, chart, traces: s.traces ?? [], end, ui: $state.snapshot(prefs.ui), words, nameless: t('profile.guest') }); pics = await loadPics(scene); if (!gone) painter = new Painter(scene, pics, canvas);
  }
  $effect(() => { const p = painter, { w, h } = box, d = Math.min(2, devicePixelRatio || 1); if (!p || !w || !h || busy) return; p.set(look, Math.round(w * d), Math.round(h * d), ratio); fitted = dirty = true; });
  $effect(() => { painter?.retime(end); dirty = true; });
  const still = (): Frame | null => { const v = video; return v && ratio && v.readyState >= 2 ? { w: v.videoWidth, h: v.videoHeight, draw: (g, ...a) => g.drawImage(v, ...a) } : null; };
  function frame() {
    const p = painter; if (!p || !fitted || busy) return; const { playing } = s.state, at = player.position, v = video; if (Math.abs(at - pos) > 1) { pos = at; dirty = true; }
    if (v && ratio && v.readyState >= 1) { const want = Math.min(at, v.duration * 1000 - 60); if (playing && at < v.duration * 1000 - 60) { const x = videoSync(v.currentTime * 1000, want, rate); if (x.seek !== null && !v.seeking) v.currentTime = x.seek / 1000; if (v.playbackRate !== x.rate) v.playbackRate = x.rate; if (v.paused) void v.play().catch(() => {}); } else { if (!v.paused) v.pause(); if (!v.seeking && Math.abs(v.currentTime * 1000 - want) > 20) v.currentTime = Math.max(0, want) / 1000; } }
    if (!playing && !dirty) return; dirty = false; p.paint(at, still());
  }
  const toggle = () => { if (busy) return; if (s.state.playing || s.state.waiting) player.pause(); else player.play(); }, seek = (ms: number) => { player.seek(Math.max(0, Math.min(end, ms))); pos = player.position; dirty = true; };
  function keys(e: KeyboardEvent) {
    if (e.key === 'Escape') { if (askStop) return; e.preventDefault(); close(); return; } const on = e.target as HTMLElement; if (busy || askStop || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === ' ' && !on.closest('button, a, select, summary, input:not([type=range]), textarea')) { e.preventDefault(); if (!e.repeat) toggle(); } else if ((e.key === 'ArrowLeft' || e.key === 'ArrowRight') && !on.closest('input, select')) { e.preventDefault(); seek(player.position + (e.key === 'ArrowLeft' ? -5000 : 5000)); }
  }
  function close() { if (busy) askStop = true; else el?.close(); }

  // ── 匯出 ──
  $effect(() => { const { shape, res, fps } = look; let on = true; checking = true; void blocked({ shape, res, fps }).then((x) => { if (on) { why = x; checking = false; } }); return () => { on = false; }; });
  const left = $derived(busy?.left == null ? '' : busy.left >= 90 ? t('take.left_min', { n: Math.round(busy.left / 60) }) : t('take.left_sec', { n: Math.max(5, Math.ceil(busy.left / 5) * 5) }));
  const step = $derived(!busy ? '' : busy.stage === 'mix' ? t('take.mixing') : busy.stage === 'finish' ? t('take.finishing') : t('take.drawing', { n: Math.floor(busy.ratio * 100) }));
  function drop() { const r = result, u = url; result = null; url = ''; if (r) setTimeout(() => { URL.revokeObjectURL(u); r.dispose(); }, 60_000); }
  async function make() {
    if (busy || !scene || !pics) return; player.pause(); drop(); error = null; busy = { stage: 'mix', ratio: 0, left: null }; stop = new AbortController(); const base = scene, art = pics, { signal } = stop; let made: Painter | null = null;
    try {
      const r = await exportVideo({ id, song, look: s.choices.look, mix: toMix(take, s.choices, 'm4a'), name: fileName(me.song_artist, me.song_title, names, 'mp4'), title: me.song_title, artist: me.song_artist, signal, painter: async (e) => (made = new Painter({ ...base, end: e }, art)), onprogress: (p) => { busy = p; if (made && canvas && p.stage === 'video') { pos = p.ratio * end; const g = canvas.getContext('2d')!; g.setTransform(1, 0, 0, 1, 0, 0); g.globalAlpha = 1; g.imageSmoothingQuality = 'high'; g.drawImage(made.canvas, 0, 0, canvas.width, canvas.height); } } });
      if (gone) { r.dispose(); return; } result = r; url = URL.createObjectURL(r.file);
    } catch (e) { if (!aborted(e)) error = e instanceof ExportFail ? t(`take.fail.${e.code as FailCode}`) : errorText(e); } finally { busy = null; stop = null; askStop = false; dirty = true; }
  }
  $effect(() => { if (!busy) return; const f = (e: BeforeUnloadEvent) => e.preventDefault(); addEventListener('beforeunload', f); return () => removeEventListener('beforeunload', f); });
  const canShare = $derived(!!result && !!navigator.canShare?.({ files: [result.file] })), info = $derived(result ? t('take.done_info', { len: clock(result.seconds * 1000), size: Math.max(1, Math.round(result.file.size / 1e6)) }) : '');
  async function share() { if (result) try { await navigator.share({ files: [result.file], title: me.song_title }); } catch (e) { if (!aborted(e)) toast(t('take.share_failed'), 'bad'); } }
  async function only(format: TakeFormat) {
    if (sound) return; sound = { format, n: 0 }; const { signal } = (soundStop = new AbortController());
    try { const { download_url } = await api.takeMix(id, toMix(take, s.choices, format), signal), data = await getFile(download_url, signal, (n) => { if (sound) sound = { format, n }; }), u = URL.createObjectURL(new Blob([data], { type: format === 'm4a' ? 'audio/mp4' : 'audio/flac' })), a = document.createElement('a'); a.href = u; a.download = fileName(me.song_artist, me.song_title, names, format); a.click(); setTimeout(() => URL.revokeObjectURL(u), 60_000); }
    catch (e) { if (!aborted(e)) toast(`${t('take.audio_failed')}${t('common.sep.colon')}${e instanceof ApiFail ? errorText(e) : t('take.fail.sound')}`, 'bad'); } finally { sound = null; soundStop = null; }
  }
  const percent = (v: number) => `${Math.round(v * 100)}%`, ms = (v: number) => `${v > 0 ? '+' : v < 0 ? '−' : ''}${Math.abs(v)} ms`;
  const effects = $derived([{ value: 'same' as const, label: t('take.same') }, ...PRESETS.map((p) => ({ value: p, label: p === 'off' ? t('take.fx_off') : t(`stage.fx.preset.${p}`) }))]);
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_no_noninteractive_tabindex -->
<dialog bind:this={el} class={['export', look.shape]} aria-label={t('take.title')} tabindex="-1" closedby={busy ? 'none' : 'closerequest'} onkeydown={keys} oncancel={(e) => { if (e.target === el && busy) { e.preventDefault(); askStop = true; } }} onclose={(e) => { if (e.target === el) onclose(); }}>
  <header><h2>{t('take.title')}</h2><IconButton label={t('common.close')} onclick={close}><X /></IconButton></header>
  <section class="view" aria-label={t('take.preview')}>
    <div class="room" bind:this={room}><canvas bind:this={canvas} style:width="{box.w}px" style:height="{box.h}px" onclick={toggle} aria-hidden="true"></canvas></div>
    {#if song.video}<video bind:this={video} src={fileUrl(song.id, song.video.path)} muted playsinline preload="auto" aria-hidden="true" onloadedmetadata={(e) => { const v = e.currentTarget; ratio = v.videoWidth ? v.videoWidth / v.videoHeight : null; }} onloadeddata={() => (dirty = true)} onseeked={() => (dirty = true)} onerror={() => (ratio = null)}></video>{/if}
    <div class={['bar', { off: busy }]} inert={!!busy}>
      <IconButton label={t(s.state.playing || s.state.waiting ? 'take.pause' : 'take.play')} onclick={toggle}>{#if s.state.playing || s.state.waiting}<Pause />{:else}<Play />{/if}</IconButton>
      <input type="range" min="0" max={end} step="100" value={pos} aria-label={t('take.seek')} aria-valuetext={clock(pos / rate)} style:--v="{(pos / end) * 100}%" oninput={(e) => seek(e.currentTarget.valueAsNumber)} /><span class="num tm">{clock(pos / rate)} / {clock(end / rate)}</span>
    </div>
    <p class="note" role="status">{#if s.state.error}<span class="bad">{t('take.load_failed')}{t('common.sep.colon')}{errorText(s.state.error)}</span> <button type="button" class="link" onclick={() => player.retry()}>{t('common.retry')}</button>{:else if !s.state.ready}{t('take.loading', { n: Math.floor(s.state.progress * 100) })}{/if}</p>
  </section>

  <div class={['set', { off: busy }]} inert={!!busy}>
    <section><h3>{t('take.picture')}</h3>
      <Segmented label={t('take.shape')} options={[{ value: 'wide', label: t('take.wide') }, { value: 'tall', label: t('take.tall') }]} value={look.shape} onchange={(shape) => s.look({ shape })} />
      <div class="sw"><Toggle label={t('take.card')} checked={look.card} onchange={(card) => s.look({ card })} /><Toggle label={t('take.lane')} checked={look.lane} onchange={(lane) => s.look({ lane })} /><Toggle label={t('take.score')} checked={look.score} onchange={(score) => s.look({ score })} /><Toggle label={t('take.end')} checked={look.end} onchange={(x) => s.look({ end: x })} /></div>
      <details open={!!why && why === 'h264'}><summary>{t('take.advanced')}<ChevronDown size={18} /></summary><div class="adv"><div><span>{t('take.res')}</span><Segmented label={t('take.res')} options={[{ value: '1080', label: '1080p' }, { value: '720', label: '720p' }]} value={String(look.res)} onchange={(v) => s.look({ res: v === '720' ? 720 : 1080 })} /></div><div><span>{t('take.fps')}</span><Segmented label={t('take.fps')} options={[{ value: '30', label: '30 fps' }, { value: '60', label: '60 fps' }]} value={String(look.fps)} onchange={(v) => s.look({ fps: v === '60' ? 60 : 30 })} /></div></div></details>
    </section>
    <section><h3>{t('take.sound')}</h3>
      {#each ['instrumental', 'backing', 'lead'] as const as k (k)}<Slider label={t(`take.${k}`)} max={MAX_LEVEL} format={percent} value={levels[k]} oninput={(v) => s.levels({ [k]: v })} />{/each}
      {#if take.fill.length}<Toggle label={t('take.fill')} checked={levels.fill} onchange={(fill) => s.levels({ fill })} />{/if}
    </section>
    <section><h3>{t('take.singers')}</h3>
      {#each singers as x (x.id)}{const v = $derived(s.voice(x.id))}<div class="who">
        <Avatar profile={x.profile} size={40} /><div class={['vol', { mute: v.mute }]}><Slider label={x.name} max={MAX_VOICE} format={percent} value={v.level} oninput={(level) => s.setVoice(x.id, { level, mute: false })} /></div><IconButton label={t(v.mute ? 'take.unmute' : 'take.mute', { name: x.name })} pressed={v.mute} onclick={() => s.setVoice(x.id, { mute: !v.mute })}>{#if v.mute}<VolumeX size={20} />{:else}<Volume2 size={20} />{/if}</IconButton>
        <details open={x.more}><summary aria-label="{x.name}{t('common.sep.colon')}{t('take.delay')}{t('common.sep.and')}{t('take.effect')}">{t('take.delay')}{t('common.sep.and')}{t('take.effect')}<ChevronDown size={18} /></summary><Slider label={t('take.delay')} min={-MAX_DELAY} max={MAX_DELAY} step={10} format={ms} value={v.delay} oninput={(delay) => s.setVoice(x.id, { delay })} /><small>{t('take.delay_hint')}</small><div class="fx"><span>{t('take.effect')}</span><Pick label={t('take.effect_of', { name: x.name })} value={v.fx} options={effects} onchange={(fx) => s.setVoice(x.id, { fx })} /></div></details>
      </div>{/each}
    </section>
    <section class="more"><Button variant="ghost" disabled={!s.changed} onclick={() => s.reset()}><RotateCcw size={18} />{t('take.reset')}</Button>
      <div class="only"><span role="status">{sound ? t('take.audio_making', { n: Math.floor(sound.n * 100) }) : t('take.audio')}</span><Button disabled={!!sound} onclick={() => only('m4a')}>M4A</Button><Button disabled={!!sound} onclick={() => only('flac')}>FLAC</Button></div>
      <p>{t('take.rights')}</p></section>
  </div>

  <footer>
    {#if busy}<div class="run"><p role="status"><b>{step}</b><span>{left}</span></p><progress max="1" value={busy.stage === 'mix' ? undefined : busy.ratio} aria-label={t('take.title')}></progress><small>{t('take.keep')}</small></div><Button onclick={() => (askStop = true)}>{t('take.cancel')}</Button>
    {:else if result}<div class="run"><p role="status"><b>{t('take.done')}</b><span class="num">{info}</span></p>{#if result.noVideo}<small>{t('take.no_video')}</small>{/if}<button type="button" class="link" onclick={drop}>{t('take.again')}</button></div>{#if canShare}<Button onclick={share}><Share2 size={20} />{t('take.share')}</Button>{/if}<a class="dl" href={url} download={result.file.name}><Download size={20} />{t('take.save')}</a>
    {:else}{#if error || why}<p class="why" role="alert">{#if error}<b>{t('take.failed')}</b>{error}{:else if why}{t(`take.fail.${why}`)} {t('take.audio_ok')}{/if}</p>{/if}{#if !why}<Button variant="primary" wide disabled={checking || !painter || !!sound} onclick={make}>{checking ? t('take.checking') : t('take.make')}</Button>{/if}{/if}
  </footer>
  <Confirm bind:open={askStop} title={t('take.stop_ask')} hint={t('take.stop_hint')} cancel={t('take.go_on')} action={t('take.stop')} onyes={() => stop?.abort()} />
</dialog>

<style>
  :global(html:has(dialog.export[open])) { overflow: hidden; }
  dialog { width: 100%; height: 100dvh; max-width: none; max-height: none; margin: 0; padding: 0; border: 0; background: var(--bg); color: inherit; outline: none; overflow: clip; grid-template: auto minmax(0, 1fr) auto / minmax(0, 1fr) calc(420px * var(--scale)); grid-template-areas: 'view head' 'view set' 'view foot'; } dialog[open] { display: grid; animation: in .24s var(--ease); } @keyframes in { from { opacity: 0; transform: translateY(16px); } } dialog::backdrop { background: var(--bg); }
  header { grid-area: head; display: flex; align-items: center; justify-content: space-between; padding: 16px 16px 8px 24px; } h2 { font-size: var(--t-lg); } h3 { margin-bottom: 14px; font-size: var(--t); font-weight: 900; }
  .view { grid-area: view; display: flex; flex-direction: column; gap: 14px; min-height: 0; padding: clamp(16px, 2.6vw, 40px); padding-bottom: 14px; } .room { flex: 1; min-height: 0; display: grid; place-items: center; } canvas { display: block; border-radius: 6px; background: #000; cursor: pointer; } video { position: absolute; width: 1px; height: 1px; opacity: 0; pointer-events: none; }
  .bar { display: flex; align-items: center; gap: 12px; } .tm { color: var(--ink-2); font-size: var(--t-sm); white-space: nowrap; } .note { min-height: 1.5em; font-size: var(--t-sm); color: var(--ink-2); } .bad { color: var(--bad); }
  .bar input { flex: 1; min-width: 0; appearance: none; height: 44px; background: none; cursor: pointer; } .bar input::-webkit-slider-runnable-track { height: 4px; border-radius: 2px; background: linear-gradient(90deg, var(--ink) var(--v), var(--fill-3) var(--v)); } .bar input::-webkit-slider-thumb { appearance: none; width: 18px; height: 18px; margin-top: -7px; border-radius: 50%; background: var(--ink); } .bar input::-moz-range-track { height: 4px; border-radius: 2px; background: var(--fill-3); } .bar input::-moz-range-progress { height: 4px; border-radius: 2px; background: var(--ink); } .bar input::-moz-range-thumb { width: 18px; height: 18px; border: 0; border-radius: 50%; background: var(--ink); }
  .set { position: relative; grid-area: set; overflow: auto; overscroll-behavior: contain; padding: 8px 24px 24px; } .set section + section { margin-top: 36px; } .off { opacity: .45; } .sw { margin-top: 10px; }
  summary { display: flex; align-items: center; gap: 6px; min-height: 44px; font-size: var(--t-sm); font-weight: 700; color: var(--ink-2); cursor: pointer; list-style: none; } summary::-webkit-details-marker { display: none; } summary:hover { color: var(--ink); } summary :global(svg) { transition: transform .18s var(--ease); } details[open] > summary :global(svg) { transform: rotate(180deg); }
  .adv { display: grid; gap: 12px; padding: 4px 0 8px; } .adv > div, .fx, .only { display: flex; align-items: center; justify-content: space-between; gap: 12px; font-size: var(--t-sm); font-weight: 700; } small { font-size: var(--t-xs); color: var(--ink-2); }
  .who { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; gap: 0 14px; align-items: center; } .who + .who { margin-top: 14px; } .who details { grid-column: 2 / -1; padding-bottom: 6px; } .fx { margin-top: 10px; } .fx > span { flex: none; } .vol :global(label > span) { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; } .mute { opacity: .45; }
  .more { display: grid; gap: 14px; justify-items: start; } .more > :global(:first-child) { margin-left: calc(-20px * var(--scale)); } .more p { font-size: var(--t-xs); color: var(--ink-2); } .only { width: 100%; } .only span { flex: 1; }
  footer { grid-area: foot; display: flex; flex-wrap: wrap; align-items: center; justify-content: flex-end; gap: 10px; padding: 14px 24px calc(18px + env(safe-area-inset-bottom)); border-top: 1px solid var(--line); } .run { flex: 1 1 180px; min-width: 0; } .run p { display: flex; flex-wrap: wrap; align-items: baseline; gap: 0 12px; } .run span { font-size: var(--t-sm); color: var(--ink-2); } .why { flex: 1 1 100%; font-size: var(--t-sm); color: var(--ink-2); } .why b { display: block; color: var(--bad); }
  progress { appearance: none; display: block; width: 100%; height: 4px; margin: 10px 0 8px; border: 0; border-radius: 2px; overflow: hidden; background: var(--fill-3); } progress::-webkit-progress-bar { background: var(--fill-3); } progress::-webkit-progress-value { background: var(--accent); } progress::-moz-progress-bar { background: var(--accent); }
  .link { font-size: var(--t-sm); color: var(--ink-2); text-decoration: underline; text-underline-offset: 4px; min-height: 32px; } .link:hover { color: var(--ink); }
  .dl { display: inline-flex; align-items: center; gap: 8px; min-height: var(--ctl); padding: 0 calc(20px * var(--scale)); border-radius: 99px; background: var(--accent); color: var(--on-accent); font-weight: 700; }
  @media (max-width: 759px) {
    dialog { grid-template: auto auto minmax(0, 1fr) auto / minmax(0, 1fr); grid-template-areas: 'head' 'view' 'set' 'foot'; } header { padding: calc(6px + env(safe-area-inset-top)) 8px 2px 16px; } .view { padding: 0 0 6px; gap: 2px; border-bottom: 1px solid var(--line); } .room { flex: none; height: calc(100vw * 9 / 16); } .tall .room { height: 40dvh; } canvas { border-radius: 0; } .bar { padding-inline: 6px 16px; gap: 6px; } .note { padding-inline: 16px; } .note:empty { display: none; } .set { padding: 20px 16px 24px; } footer { padding: 10px 16px calc(12px + env(safe-area-inset-bottom)); }
  }
  @media (prefers-reduced-motion: reduce) { dialog[open] { animation: none; } }
</style>
