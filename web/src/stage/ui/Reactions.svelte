<script lang="ts">
  import { REACTIONS, type ReactionId } from '@/lib/rtc/reactions';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import { motion } from '@/lib/ui/motion';
  import type { Reactions } from '../reactions.svelte';
  /**
   * Emoji sent from phones. Drawn behind the lyrics and pitch lines, so they never block the text.
   */
  let {
    items,
    level = 0,
    words = null,
  }: {
    items: Reactions;
    /**
     * Top edge of the lyrics (fraction of the screen). Below it things are faded so the text stays
     * legible
     */
    words?: number | null;
    /** Effect reduction level: from 1 half the particles, from 2 none */
    level?: number;
  } = $props();
  const how = motion(),
    full = how === 'full',
    src = (id: ReactionId) => (full ? REACTIONS[id].src : REACTIONS[id].still);

  type Style = 'rise' | 'rain' | 'pop';
  const STYLE: Record<ReactionId, Style> = {
    heart: 'rise',
    fire: 'rise',
    laugh: 'rain',
    cry: 'rain',
    clap: 'pop',
    party: 'pop',
  };
  const INK = ['#ffd166', '#ff7a90', '#7ad7ff', '#8ce99a', '#c9a2ff', '#fff'],
    r = (a: number, b: number) => a + Math.random() * (b - a),
    pick = <T,>(a: T[]) => a[Math.floor(Math.random() * a.length)];
  interface Bit {
    style: string;
    paper: boolean;
  }
  /**
   * Particles of the effect. Uses only transform and opacity, leaving the work to the compositor.
   */
  function bits(id: ReactionId): Bit[] {
    if (!full || level > 1) return [];
    const k = level ? 0.5 : 1,
      kind = STYLE[id],
      out: Bit[] = [];
    const add = (
      n: number,
      paper: boolean,
      f: (i: number) => {
        x: number;
        y: number;
        dx: number;
        up: number;
        dy: number;
        s: number;
        rot: number;
        ms: number;
        wait: number;
      },
    ) => {
      for (let i = 0; i < Math.round(n * k); i++) {
        const b = f(i);
        out.push({
          paper,
          style: `left:${b.x}%;top:${b.y}%;--dx:${b.dx}vw;--up:${b.up}vh;--dy:${b.dy}vh;--s:${b.s};--r:${b.rot}deg;--ms:${b.ms}ms;--w:${b.wait}ms;${paper ? `--c:${pick(INK)}` : ''}`,
        });
      }
    };
    if (kind === 'rise')
      add(26, false, (i) => ({
        x: ((i + Math.random()) / 26) * 100,
        y: 104,
        dx: r(-3, 3),
        up: 0,
        dy: -r(45, 105),
        s: r(0.6, 1.5),
        rot: r(-14, 14),
        ms: r(1700, 2900),
        wait: r(0, 1100),
      }));
    else if (kind === 'rain')
      add(24, false, (i) => ({
        x: ((i + Math.random()) / 24) * 100,
        y: -14,
        dx: r(-2, 2),
        up: 0,
        dy: r(118, 128),
        s: r(0.6, 1.3),
        rot: r(-40, 40),
        ms: r(1500, 2500),
        wait: r(0, 1300),
      }));
    else {
      const shot = (i: number, wait: number) => {
        const left = i % 2 === 0;
        return {
          x: left ? -2 : 102,
          y: 96,
          dx: (left ? 1 : -1) * r(6, 46),
          up: -r(45, 92),
          dy: r(18, 40),
          rot: r(-540, 540),
          wait,
        };
      };
      add(id === 'party' ? 10 : 24, false, (i) => ({
        ...shot(i, r(0, 900)),
        s: r(0.6, 1.25),
        rot: r(-60, 60),
        ms: r(1900, 2700),
      }));
      if (id === 'party')
        add(110, true, (i) => ({
          ...shot(i, i < 60 ? r(0, 200) : r(700, 1000)),
          s: r(0.6, 1.4),
          ms: r(2100, 3200),
        }));
    }
    return out;
  }
</script>

<div
  class={['fx', how, { veiled: words !== null }]}
  style:--w={words === null ? null : `${words * 100}%`}
  aria-hidden="true"
>
  {#if items.burst}{const b = $derived(items.burst)}
    {#key b.n}
      <div class="burst">
        {#if full && b.id === 'fire'}<i class="glow"></i>{/if}
        {#each bits(b.id) as p, i (i)}<span
            class={['bit', STYLE[b.id], { paper: p.paper }]}
            style={p.style}
          >
            {#if !p.paper}<img src={src(b.id)} alt="" />{/if}
          </span>{/each}
      </div>
      <div class={['hero', { left: b.side < 0 }]}>
        <img src={src(b.id)} alt="" />{#key b.count}<b class="num">
            ×{b.count}
          </b>{/key}{#if b.people.length > 1}<div class="who">
            {#each b.people.slice(0, 5) as p (p.id)}<Avatar profile={p} size={36} />{/each}
          </div>{/if}
      </div>
    {/key}
  {/if}
  {#each items.floats as f (f.n)}<div
      class="float"
      style="left:{f.x * 100}%;--k:{f.size};--sway:{f.sway};--tilt:{f.tilt}deg;--ms:{f.ms}ms"
    >
      <div class="sway">
        <img src={src(f.id)} alt="" />{#if f.who}<span class={{ flip: f.x > 0.5 }}>
            <Avatar profile={f.who} size={28} />{f.who.name}
          </span>{/if}
      </div>
    </div>{/each}
</div>

<style>
  .fx {
    position: absolute;
    inset: 0;
    overflow: hidden;
    pointer-events: none;
    --e: clamp(56px, 10.5vh, 150px);
    contain: strict;
  }
  .veiled {
    mask-image: linear-gradient(#000 var(--w), rgb(0 0 0 / 0.32) calc(var(--w) + 8%));
  }
  img {
    display: block;
    width: 100%;
    height: 100%;
  }
  .float {
    position: absolute;
    bottom: calc(var(--e) * -1.2);
    width: calc(var(--e) * var(--k));
    height: calc(var(--e) * var(--k));
    margin-left: calc(var(--e) * var(--k) / -2);
    animation: up var(--ms) cubic-bezier(0.22, 0.55, 0.5, 1) both;
    will-change: transform, opacity;
  }
  @keyframes up {
    0% {
      transform: translateY(0) scale(0.3);
      opacity: 0;
    }
    9% {
      opacity: 1;
    }
    16% {
      transform: translateY(-24vh) scale(1.18);
    }
    26% {
      transform: translateY(-36vh) scale(1);
    }
    74% {
      opacity: 1;
    }
    100% {
      transform: translateY(-92vh) scale(0.86);
      opacity: 0;
    }
  }
  .sway {
    position: relative;
    width: 100%;
    height: 100%;
    animation: sway calc(var(--ms) / 2.4) ease-in-out infinite alternate;
  }
  @keyframes sway {
    from {
      transform: translateX(calc(var(--sway) * -1.6vw)) rotate(calc(var(--tilt) * -1));
    }
    to {
      transform: translateX(calc(var(--sway) * 1.6vw)) rotate(var(--tilt));
    }
  }
  .sway span {
    position: absolute;
    top: 82%;
    left: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 800;
    font-size: max(14px, 2.1vh);
    white-space: nowrap;
    text-shadow:
      0 1px 6px rgb(0 0 0 / 0.9),
      0 0 2px rgb(0 0 0 / 0.7);
  }
  .sway .flip {
    left: auto;
    right: 0;
  }
  .burst,
  .bit {
    position: absolute;
  }
  .burst {
    inset: 0;
    animation: out 0.5s 3.2s both;
  }
  @keyframes out {
    to {
      opacity: 0;
    }
  }
  .bit {
    width: calc(var(--e) * 0.9 * var(--s));
    height: calc(var(--e) * 0.9 * var(--s));
    margin-left: calc(var(--e) * -0.45);
    opacity: 0;
    will-change: transform, opacity;
    animation: rise var(--ms) var(--w) cubic-bezier(0.2, 0.6, 0.4, 1) both;
  }
  @keyframes rise {
    0% {
      opacity: 0;
      transform: translateY(0) scale(0.5);
    }
    12% {
      opacity: 1;
    }
    65% {
      opacity: 1;
    }
    100% {
      opacity: 0;
      transform: translate(var(--dx), var(--dy)) rotate(var(--r));
    }
  }
  .rain {
    animation-name: rain;
    animation-timing-function: cubic-bezier(0.45, 0, 0.9, 0.6);
  }
  @keyframes rain {
    0% {
      opacity: 1;
      transform: none;
    }
    90% {
      opacity: 1;
    }
    100% {
      opacity: 0;
      transform: translate(var(--dx), var(--dy)) rotate(var(--r));
    }
  }
  .pop {
    animation-name: pop;
    animation-timing-function: linear;
  }
  @keyframes pop {
    0% {
      opacity: 1;
      transform: scale(0.4);
      animation-timing-function: cubic-bezier(0.12, 0.7, 0.4, 1);
    }
    42% {
      opacity: 1;
      transform: translate(calc(var(--dx) * 0.72), var(--up)) rotate(calc(var(--r) * 0.5));
      animation-timing-function: cubic-bezier(0.5, 0, 0.85, 0.6);
    }
    88% {
      opacity: 1;
    }
    100% {
      opacity: 0;
      transform: translate(var(--dx), var(--dy)) rotate(var(--r));
    }
  }
  .paper {
    width: calc(1.1vh * var(--s) + 3px);
    height: calc(1.9vh * var(--s) + 4px);
    border-radius: 2px;
    background: var(--c);
  }
  .glow {
    position: absolute;
    inset: 55% 0 0;
    background: linear-gradient(
      to top,
      rgb(255 98 20 / 0.5),
      rgb(255 140 40 / 0.16) 45%,
      transparent
    );
    transform-origin: bottom;
    animation:
      glow 3.4s both,
      lick 0.22s infinite alternate;
  }
  @keyframes glow {
    0% {
      opacity: 0;
    }
    15%,
    70% {
      opacity: 1;
    }
    100% {
      opacity: 0;
    }
  }
  @keyframes lick {
    to {
      transform: scaleY(1.09);
    }
  }
  .hero {
    position: absolute;
    z-index: 1;
    top: 9%;
    right: 5vw;
    width: 26vh;
    display: grid;
    justify-items: center;
    animation: hero 0.55s cubic-bezier(0.2, 1.7, 0.4, 1) both;
  }
  .hero.left {
    right: auto;
    left: 5vw;
  }
  .hero > img {
    width: 26vh;
    height: 26vh;
  }
  @keyframes hero {
    from {
      opacity: 0;
      transform: scale(0.2) rotate(-18deg);
    }
  }
  .hero b {
    margin-top: -1.5vh;
    font-size: 7vh;
    line-height: 1;
    font-weight: 900;
    text-shadow:
      0 2px 14px rgb(0 0 0 / 0.8),
      0 0 3px rgb(0 0 0 / 0.6);
    animation: tick 0.24s var(--ease);
  }
  @keyframes tick {
    from {
      transform: scale(1.45);
    }
  }
  .who {
    display: flex;
    margin-top: 12px;
  }
  .who > :global(*) {
    box-shadow: 0 0 0 3px #101014;
  }
  .who > :global(* + *) {
    margin-left: -8px;
  }
  /* Reduced motion: only fade in and out, without moving. */
  .calm .float,
  .off .float {
    bottom: 30%;
    animation: still var(--ms) both;
    animation-duration: var(--ms) !important;
  }
  .calm .sway,
  .off .sway {
    animation: none;
  }
  @keyframes still {
    0%,
    100% {
      opacity: 0;
    }
    12%,
    80% {
      opacity: 1;
    }
  }
  .calm .hero,
  .off .hero {
    animation: none;
  }
  .calm .hero b,
  .off .hero b {
    animation: none;
  }
</style>
