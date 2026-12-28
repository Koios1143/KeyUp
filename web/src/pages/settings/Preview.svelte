<script lang="ts">
  import { onMount } from 'svelte';
  import { api, fileUrl, type Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { prefs } from '@/lib/state/prefs.svelte';
  import { fontStack } from '@/lib/ui/lyricFont';
  import Techniques from '@/stage/ui/Techniques.svelte';
  import { LINES, LOOP, NOTES, voice } from './sample';
  import TechniqueMark from '@/lib/ui/TechniqueMark.svelte';

  const p = $derived(prefs.ui.pitch),
    l = $derived(prefs.ui.lyrics),
    st = $derived(prefs.ui.stage),
    still = $derived(prefs.ui.theme.reduce_motion);
  let now = $state(3.1),
    song = $state.raw<Song | null>(null),
    sys = $state(false);
  onMount(() => {
    api.songs({ limit: 12 }).then(
      (r) => {
        song = r.items.find((s) => s.cover) ?? null;
      },
      () => {},
    );
    const m = matchMedia('(prefers-reduced-motion: reduce)');
    sys = m.matches;
  });
  $effect(() => {
    if (still || sys) {
      now = 3.1;
      return;
    }
    let raf = 0;
    const t0 = performance.now() - 3100;
    const f = (x: number) => {
      now = ((x - t0) / 1000) % LOOP;
      raf = requestAnimationFrame(f);
    };
    raf = requestAnimationFrame(f);
    return () => cancelAnimationFrame(raf);
  });

  const font = $derived(fontStack('ja', prefs.ui.theme.font));
  const W = 1600,
    HEAD = 340,
    H = $derived(900 * p.height),
    scale = $derived((W - HEAD) / p.seconds_ahead);
  const x = (s: number) => HEAD + (s - now) * scale,
    y = (m: number) => H * 0.9 - ((m - 57) / 12) * H * 0.78;
  const notes = $derived(
    [-LOOP, 0, LOOP]
      .flatMap((o) =>
        NOTES.map((n) => ({
          ...n,
          id: `${o}${n.start}`,
          a: x(n.start + o),
          b: x(n.end + o),
          y: y(n.midi),
        })),
      )
      .filter((n) => n.b > -20 && n.a < W + 20),
  );
  const curve = $derived(
    notes
      .map((n, i) => {
        const q = notes[i - 1],
          gap = !q || n.a - q.b > 30;
        return `${gap ? 'M' : 'L'}${n.a + (gap ? 0 : 14)} ${n.y}L${n.b - 14} ${n.y}`;
      })
      .join(''),
  );
  const trail = $derived.by(() => {
    let d = '',
      pen = false;
    for (let s = now - (p.show_tail ? 1.8 : 0.05); s <= now; s += 0.02) {
      const v = voice(s);
      if (v === null) {
        pen = false;
        continue;
      }
      d += `${pen ? 'L' : 'M'}${x(s).toFixed(1)} ${y(v).toFixed(1)}`;
      pen = true;
    }
    return d;
  });
  const dot = $derived(voice(now)),
    cur = $derived(now < 5.2 ? 0 : now < 9.4 ? 1 : 2);
  const bg = $derived(
      st.backdrop !== 'black' && st.backdrop !== 'color' && song?.cover
        ? `url("${fileUrl(song.id, song.cover.path)}")`
        : 'none',
    ),
    solid = $derived(
      st.backdrop === 'black'
        ? '#000'
        : `color-mix(in srgb, ${song?.color ?? '#5b6b8c'} 55%, #101014)`,
    );
  /**
   * The count is positioned as on the stage: above the lyrics, and stacked vertically on top when
   * the circle is on the right.
   */
  const left = $derived(p.technique_side === 'left'),
    aside = $derived(p.technique_style === 'badge' && !left),
    TALLY = [{ id: 'all', color: null, n: { vibrato: 3, scoop: 5, kobushi: 1, fall: 2 } }];
  const ruby = $derived(l.ruby.includes('ja')),
    wipe = (a: number, b: number, on: boolean) =>
      on ? Math.min(1, Math.max(0, (now - a) / (b - a))) : 0;
</script>

<figure aria-label={t('settings.look.preview')}>
  <div class="bg {st.backdrop}" style:background-image={bg} style:background-color={solid}></div>
  <div class="dim" style:opacity={st.dim}></div>
  {#if p.style !== 'off'}
    <svg viewBox="0 0 {W} {H}" style:height="{p.height * 100}%" aria-hidden="true">
      {#if p.show_grid}<g stroke="rgb(255 255 255 / .16)" stroke-width="1.5">
          {#each [58, 60, 62, 64, 66, 68] as m (m)}<path d="M0 {y(m)}H{W}" />{/each}
        </g>{/if}
      <g fill="none" stroke="rgb(255 255 255 / .6)" stroke-linecap="round" stroke-linejoin="round">
        {#if p.style === 'line'}{#each notes as n (n.id)}<path
              d="M{n.a + 3} {n.y}H{n.b - 6}"
              stroke-width="5"
            />{/each}
        {:else if p.style === 'curve'}<path d={curve} stroke-width="7" />
        {:else if p.style === 'dots'}{#each notes as n (n.id)}<path
              d="M{n.a + 8} {n.y}H{n.b - 6}"
              stroke-width="12"
              stroke-dasharray="0 26"
            />{/each}
        {:else}{#each notes as n (n.id)}<rect
              x={n.a + 2}
              y={n.y - 14}
              width={Math.max(4, n.b - n.a - 5)}
              height="28"
              rx="9"
              stroke-width="2.5"
              fill="rgb(255 255 255 / .22)"
            />{/each}{/if}
      </g>
      {#if p.show_start}<path
          d="M{HEAD} {H * 0.06}V{H * 0.96}"
          stroke="rgb(255 255 255 / .6)"
          stroke-width="3"
        />{/if}
      <path
        d={trail}
        fill="none"
        stroke="var(--a)"
        stroke-width={p.style === 'bars' ? 12 : 8}
        stroke-linecap="round"
        stroke-linejoin="round"
      />
      {#if dot !== null}<circle cx={HEAD} cy={y(dot)} r="13" fill="var(--a)" />{/if}
      {#if p.show_techniques}{#each notes.slice(0, 2) as n, i (n.id)}{#if n.b < HEAD}<TechniqueMark
              kind={i ? 'vibrato' : 'scoop'}
              look={p.technique_style}
              x={(n.a + n.b) / 2 - 24}
              y={l.layout === 'on_pitch' ? n.y + 18 : n.y - 66}
              width="48"
              height="48"
              color="var(--a)"
            />{/if}{/each}{/if}
      {#if l.layout === 'on_pitch'}<g
          class="words"
          style:font-family={font}
          font-size={44 * l.scale}
        >
          {#each notes as n (n.id)}<text
              x={n.a}
              y={n.y - 26}
              fill={n.b < HEAD ? 'var(--a)' : '#fff'}
              opacity={n.b < HEAD ? 1 : n.a < HEAD ? 1 : l.idle_opacity + 0.2}
              stroke="#000"
              stroke-width={l.outline * 2}
              paint-order="stroke"
            >
              {n.text}
            </text>{/each}
        </g>{/if}
    </svg>
    {#if p.show_judge && ((now > 4.9 && now < 6.2) || still || sys)}<b
        class="judge"
        style:top="{p.height * 100 + 2}%"
      >
        {t('settings.look.perfect')}
      </b>{/if}
  {/if}

  {#snippet tally()}<div class={['tally', { aside }]}>
      <Techniques list={TALLY} look={p.technique_style} column={aside} {left} />
    </div>{/snippet}
  {#if p.show_technique_count && aside}{@render tally()}{/if}
  <div class="low">
    {#if p.show_technique_count && !aside}{@render tally()}{/if}
    {#if l.layout !== 'on_pitch' || p.style === 'off'}
      <div
        class="lyrics {l.layout}"
        style:--ls={l.scale}
        style:font-family={font}
        style:-webkit-text-stroke={l.outline ? `${l.outline * 0.12}cqi #000` : undefined}
      >
        {#each l.layout === 'scroll' ? LINES : cur === 2 ? LINES.slice(1) : LINES.slice(0, 2) as line (line.translation)}{const i =
            $derived(LINES.indexOf(line))}
          <div class={['ln', { cur: i === cur }]}>
            <p>
              {#each line.tokens as k (k.start)}{const w = $derived(wipe(k.start, k.end, i <= cur))}
                <span class="tok">
                  {#if ruby}<small>{k.ruby ?? '\u00a0'}</small>{/if}<span class="ch">
                    <i style:opacity={l.idle_opacity}>{k.text}</i><i
                      class="on"
                      aria-hidden="true"
                      style:clip-path="inset(-20% {(1 - w) * 100}% -20% 0)"
                    >
                      {k.text}
                    </i>
                  </span>{#if l.roman}<small class="ro">{k.roman}</small>{/if}
                </span>{/each}
            </p>
            {#if l.translation}<p class="tr">{line.translation}</p>{/if}
          </div>
        {/each}
      </div>
    {/if}
  </div>
</figure>

<style>
  figure {
    position: relative;
    aspect-ratio: 16 / 9;
    border-radius: 10px;
    overflow: hidden;
    container-type: inline-size;
    background: #000;
    color: #fff;
    user-select: none;
  }
  .bg,
  .dim {
    position: absolute;
    inset: 0;
    background-size: cover;
    background-position: center;
  }
  .bg.cover {
    filter: blur(3cqi) saturate(1.1);
    transform: scale(1.2);
  }
  .dim {
    background: #000;
  }
  svg {
    position: absolute;
    top: 3%;
    left: 0;
    width: 100%;
    overflow: visible;
  }
  .words {
    font-weight: 700;
  }
  .judge {
    position: absolute;
    left: 22%;
    font-size: 1.8cqi;
    font-weight: 900;
    color: #ffd75e;
    text-shadow: 0 1px 6px rgb(0 0 0 / 0.62);
  }
  .low {
    position: absolute;
    inset: auto 5% 7%;
  }
  .tally {
    --tv: 2.2cqi;
    margin: 0 -2% 1cqi;
  }
  .tally:last-child {
    margin-bottom: 30cqi;
  }
  .tally.aside {
    position: absolute;
    top: 13%;
    right: 3%;
    margin: 0;
  }
  .lyrics {
    display: grid;
    gap: calc(1.6cqi * var(--ls));
    paint-order: stroke fill;
  }
  .ln {
    width: fit-content;
  }
  .karaoke .ln:last-child {
    justify-self: end;
  }
  .scroll {
    justify-items: center;
    text-align: center;
  }
  .scroll .ln {
    transition:
      opacity 0.3s,
      transform 0.3s var(--ease);
  }
  .scroll .ln:not(.cur) {
    opacity: 0.55;
    transform: scale(0.72);
  }
  p {
    display: flex;
    align-items: flex-end;
    white-space: nowrap;
  }
  .scroll p {
    justify-content: center;
  }
  .tok {
    display: grid;
    justify-items: center;
    font-size: calc(5.2cqi * var(--ls));
    line-height: 1.18;
    font-weight: 900;
  }
  small {
    font-size: 0.34em;
    line-height: 1.2;
    font-weight: 700;
  }
  .ro {
    font-weight: 500;
    opacity: 0.85;
    padding: 0 0.25em;
  }
  .ch {
    position: relative;
  }
  i {
    font-style: normal;
  }
  .on {
    position: absolute;
    inset: 0;
    color: var(--a);
  }
  .tr {
    font-size: calc(2.2cqi * var(--ls));
    font-weight: 500;
    opacity: 0.8;
  }
  .karaoke .ln:last-child .tr {
    justify-content: flex-end;
  }
</style>
