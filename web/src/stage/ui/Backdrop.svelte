<script lang="ts">
  import { onMount } from 'svelte';
  import { MediaQuery } from 'svelte/reactivity';
  import { fileUrl, type BackgroundItem, type Song } from '@/lib/api';
  import { skin } from '@/lib/state/skin.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { backgrounds } from '../backgrounds.svelte';
  import { canNudge, videoSync } from '../engine/clock';
  import { playable, Rotation, wants } from '../render/rotation';
  import type { Stage } from '../stage.svelte';
  import Blur from './Blur.svelte';
  import Rotator from './Rotator.svelte';
  import { shade } from './shade';
  /**
   * Background: video, cover, solid color or black. The video is muted and follows the audio clock.
   * When `quiet` (preparing and result screens), only the blurred cover is used. When the song has
   * no video or cover, or they fail to load, rotate the backgrounds prepared by the owner.
   */
  let {
    song,
    stage,
    quiet = false,
    level = 0,
    lane = null,
    words = 1,
    playing = $bindable(false),
  }: {
    song: Song | null;
    stage: Stage;
    quiet?: boolean;
    /**
     * Effect reduction level: from 1 the slideshow does not fade, from 2 slideshow videos show only
     * a still image
     */
    level?: number;
    /** Position of the pitch area, dimmed locally when shown */
    lane?: {
      y: number;
      h: number;
    } | null;
    /**
     * Top edge of the lyrics (fraction of the screen); dimming of burned-in video subtitles starts
     * here
     */
    words?: number;
    /** The song's own video is playing; slideshow videos do not count */
    playing?: boolean;
  } = $props();
  let video = $state<HTMLVideoElement>(),
    bad = $state(false),
    shown = $state(false),
    noCover = $state(false);
  /**
   * When the host has videos turned off, songs are treated as having no video, and the slideshow
   * keeps only images.
   */
  const videos = $derived(session.info?.features.video !== false),
    clip = $derived(videos ? (song?.video ?? null) : null),
    /**
     * Stage background brought by a skin: covers the cover art and solid color, but the song's own
     * video still plays
     */
    art = $derived(
      skin.look.draw.stage.map((url): BackgroundItem => ({
        id: url,
        kind: 'image',
        name: '',
        url,
        width: 0,
        height: 0,
        duration_ms: null,
        bytes: 0,
      })),
    ),
    slides = $derived(art.length ? art : playable(backgrounds.items, videos));
  const src = $derived(
      song && clip && skin.look.stage.backdrop === 'video' ? fileUrl(song.id, clip.path) : null,
    ),
    cover = $derived(
      song?.cover && ['video', 'cover'].includes(skin.look.stage.backdrop)
        ? fileUrl(song.id, song.cover.path)
        : null,
    );
  const covered = $derived(!!src && !bad && shown && !quiet),
    dim = $derived(quiet ? Math.max(0.5, skin.look.stage.dim) : skin.look.stage.dim),
    veil = $derived(
      shade({
        dim,
        lane: skin.look.stage.backdrop === 'black' && !art.length ? null : lane,
        strip: covered && skin.look.stage.subtitles === 'dim' ? words : null,
      }),
    );
  // The slideshow progress is kept here: it continues across song changes and setting changes
  // instead of starting over.
  const rotation = new Rotation<BackgroundItem>(),
    calm = new MediaQuery('(prefers-reduced-motion: reduce)');
  let filled = $state(false);
  const rotate = $derived(
    slides.length > 0 &&
      (art.length
        ? quiet || !covered
        : wants(
            {
              backdrop: skin.look.stage.backdrop,
              song: !!song,
              video: !clip ? 'none' : bad ? 'bad' : 'ok',
              cover: !!cover && !noCover,
            },
            backgrounds.settings,
          )),
  );
  $effect.pre(() => rotation.set(slides, !art.length && backgrounds.settings.shuffle));
  onMount(() => backgrounds.open());
  $effect(() => {
    playing = !!src && !bad;
  });
  $effect(() => {
    void src;
    bad = false;
    shown = false;
  });
  $effect(() => {
    void cover;
    noCover = false;
  });
  // Compare every 120 ms; there is no need to change speed every frame.
  $effect(() => {
    const v = video;
    if (!v || quiet) {
      v?.pause();
      return;
    }
    const nudge = canNudge(navigator.userAgent);
    let sought = 0;
    const id = setInterval(() => {
      const e = stage.engine;
      if (!e || v.readyState < 2) return;
      const want = e.position() + stage.videoOffset + stage.screenDelay * stage.rate;
      if (!e.playing) {
        if (!v.paused) v.pause();
        if (Math.abs(v.currentTime * 1000 - want) > 250 && !v.seeking && want < v.duration * 1000)
          v.currentTime = Math.max(0, want / 1000);
        return;
      }
      if (want < 0 || want >= v.duration * 1000 - 60) {
        if (!v.paused) v.pause();
        return;
      }
      if (v.paused) void v.play().catch(() => {});
      if (v.seeking) return;
      const rate = stage.rate,
        s = videoSync(v.currentTime * 1000, want, rate, nudge);
      // When speed cannot be nudged, wait for the picture to settle after a jump, to avoid jumping
      // repeatedly.
      if (
        s.seek !== null &&
        (nudge ||
          Math.abs(s.seek - v.currentTime * 1000) > 250 ||
          performance.now() - sought > 3000)
      ) {
        sought = performance.now();
        v.currentTime = (s.seek + 40 * rate) / 1000;
      }
      if (Math.abs(v.playbackRate - s.rate) > 0.001) v.playbackRate = s.rate;
    }, 120);
    return () => clearInterval(id);
  });
</script>

<div class="bd" aria-hidden="true" style:--tone={song?.color ?? '#30313a'}>
  {#if skin.look.stage.backdrop !== 'black'}<i class={['tone', { covered: covered || filled }]}
    ></i>{/if}
  {#if cover && !noCover}<Blur
      src={cover}
      hidden={covered || filled}
      onerror={() => (noCover = true)}
    />{/if}
  {#if rotate}<Rotator
      {rotation}
      seconds={backgrounds.settings.seconds}
      blurred={quiet && !art.length}
      still={quiet || level >= 2}
      smooth={level < 1 && !calm.current && !skin.look.theme.reduce_motion}
      paused={() => !stage.engine?.playing}
      bind:filled
    />{/if}
  {#if src && !bad}<!-- svelte-ignore a11y_media_has_caption --><video
      bind:this={video}
      {src}
      muted
      playsinline
      preload="auto"
      disablepictureinpicture
      class={{ shown: covered }}
      onloadeddata={() => (shown = true)}
      onerror={() => (bad = true)}
    ></video>{/if}
  <i style:background={veil}></i>
</div>

<style>
  .bd {
    position: absolute;
    inset: 0;
    overflow: hidden;
    background: #000;
  }
  i,
  video {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
  .tone {
    background: linear-gradient(
      200deg,
      color-mix(in oklab, var(--tone) 62%, #0b0c10),
      color-mix(in oklab, var(--tone) 16%, #08090b) 70%
    );
  }
  .covered {
    visibility: hidden;
    transition: visibility 0s 0.7s;
  }
  video {
    object-fit: cover;
    opacity: 0;
    transition: opacity 0.6s;
  }
  .shown {
    opacity: 1;
  }
</style>
