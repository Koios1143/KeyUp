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
  /** 背景：影片、封面、單色或黑色。影片靜音，跟著音訊時鐘走。`quiet` 時（準備與成績畫面）只用模糊封面。歌曲沒有影片與封面，或載不出來時，輪播房主準備的背景。 */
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
    /** 效果降低的等級：1 起輪播不淡入，2 起輪播的影片只顯示靜態畫面 */ level?: number;
    /** 音高區的位置，有顯示時局部壓暗 */ lane?: { y: number; h: number } | null;
    /** 歌詞的上緣（畫面比例）；壓暗影片字幕時從這裡開始 */ words?: number;
    /** 歌曲自己的影片在播放；輪播的影片不算 */ playing?: boolean;
  } = $props();
  let video = $state<HTMLVideoElement>(),
    bad = $state(false),
    shown = $state(false),
    noCover = $state(false);
  /** 主機關閉影片時，歌曲當成沒有影片，輪播也只剩圖片。 */ const videos = $derived(
      session.info?.features.video !== false,
    ),
    clip = $derived(videos ? (song?.video ?? null) : null),
    /** skin 帶來的舞台背景：蓋過封面與單色，但歌曲自己的影片照常播放 */ art = $derived(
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
  // 輪播的進度放在這裡：換歌或改設定都接著播，不從頭開始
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
  // 每 120 毫秒比對一次；不需要每個畫面都改速度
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
      // 不能微調時，跳完先等畫面穩定，才不會連續跳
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
