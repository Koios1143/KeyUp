<script lang="ts">
  import type { Lang, Line } from '@/lib/api/types';
  import { flip } from 'svelte/animate';
  import { cubicOut } from 'svelte/easing';
  import { t } from '@/lib/i18n';
  import { skin } from '@/lib/state/skin.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { readings } from '@/lib/ui/reading';
  import { currentLine, untimed } from './lines';

  /**
   * `full` shows the whole lyrics, scrollable, with tappable lines to jump between sections;
   * otherwise only the current line and the next few are shown, and whatever does not fit is
   * clipped by the parent. Untimed lyrics can only be scrolled and the current line is not marked.
   */
  let {
    lines,
    ms,
    lang = 'unknown',
    full = false,
    onseek,
  }: {
    lines: Line[];
    ms: number;
    /** Language of the song, which determines how readings are displayed */
    lang?: Lang;
    full?: boolean;
    onseek?: (ms: number) => void;
  } = $props();
  const plain = $derived(untimed(lines)),
    at = $derived(plain ? -1 : currentLine(lines, ms)),
    near = $derived(lines.slice(Math.max(0, at), Math.max(0, at) + 6)),
    calm = matchMedia('(prefers-reduced-motion: reduce)').matches || skin.look.theme.reduce_motion;
  let box = $state<HTMLElement>(),
    follow = $state(true),
    first = true;
  // The dialog must be open before heights can be measured, so this is deferred to the next frame.
  $effect(() => {
    const i = Math.max(0, at);
    if (!full || !follow || plain) return;
    const id = requestAnimationFrame(() => {
      const el = box?.querySelector<HTMLElement>(`[data-i="${i}"]`);
      if (!el || !box?.clientHeight) return;
      box.scrollTo({
        top: el.offsetTop - box.clientHeight * 0.36,
        behavior: first || calm ? 'auto' : 'smooth',
      });
      first = false;
    });
    return () => cancelAnimationFrame(id);
  });
  /** Lines that would exceed two rows on a phone need a smaller font to fit. */
  const long = (l: Line) =>
    l.tokens.reduce(
      (a, k) => a + [...k.text].reduce((n, c) => n + (c > '\u2e80' ? 1 : 0.56), 0),
      0,
    ) > 24;
  const part = (l: Line, k: { start_ms: number; end_ms: number }) =>
    ms >= k.end_ms
      ? 1
      : ms <= k.start_ms || ms < l.start_ms
        ? 0
        : (ms - k.start_ms) / Math.max(1, k.end_ms - k.start_ms);
</script>

{#snippet text(l: Line, on: boolean)}{const read = $derived(
    readings(l, lang, skin.look.lyrics),
  )}{#each l.tokens as k, i (i)}{const p = $derived(on ? part(l, k) : 0)}<span
      class={{ sung: on && p >= 1, now: on && p > 0 && p < 1 }}
      style:--p={p > 0 && p < 1 ? `${p * 100}%` : undefined}
    >
      {#if read[i]}<ruby>{k.text}<rt>{read[i]}</rt></ruby>{:else}{k.text}{/if}
    </span>{/each}{/snippet}

{#if full}
  <div
    class={['full', { plain }]}
    role="region"
    aria-label={t('remote.lyrics')}
    bind:this={box}
    onwheel={() => (follow = false)}
    ontouchmove={() => (follow = false)}
  >
    {#each lines as l, i (l.id)}
      {#if onseek && !plain}<button
          type="button"
          data-i={i}
          class={['l', { on: i === at, past: i < at }]}
          aria-current={i === at || undefined}
          onclick={() => {
            follow = true;
            onseek(l.start_ms);
          }}
        >
          {@render text(l, i === at)}
        </button>
      {:else}<p
          data-i={i}
          class={['l', { on: i === at, past: i < at }]}
          aria-current={i === at || undefined}
        >
          {@render text(l, i === at)}
        </p>{/if}
    {/each}
  </div>
  {#if !follow && !plain}<div class="back">
      <Button variant="primary" onclick={() => (follow = true)}>{t('remote.follow')}</Button>
    </div>{/if}
{:else}
  <div class="near">
    {#each near as l (l.id)}<p
        class={['l', { on: at >= 0 && l === near[0], long: long(l) }]}
        animate:flip={{ duration: calm ? 0 : 260, easing: cubicOut }}
      >
        {@render text(l, l === near[0] && at >= 0)}
      </p>{/each}
  </div>
{/if}

<style>
  .l {
    display: block;
    width: 100%;
    text-align: left;
    font-weight: 900;
    line-height: 1.32;
    color: rgb(255 255 255 / 0.5);
    overflow-wrap: anywhere;
    transition: color 0.25s;
  }
  .near {
    display: grid;
    gap: 10px;
    align-content: start;
  }
  .near .l {
    font-size: 20px;
  }
  .near .l.on {
    font-size: 28px;
    color: rgb(255 255 255 / 0.62);
  }
  @media (max-width: 759px) {
    .near .l.on.long {
      font-size: 21px;
    }
  }
  .full {
    position: absolute;
    inset: 0;
    overflow-y: auto;
    padding: 30vh 0 50vh;
    -webkit-mask: linear-gradient(transparent, #000 12%, #000 88%, transparent);
    mask: linear-gradient(transparent, #000 12%, #000 88%, transparent);
  }
  .plain {
    padding: 8vh 0 20vh;
  }
  .full.plain .l {
    color: rgb(255 255 255 / 0.86);
  }
  .full .l {
    font-size: 26px;
    padding: 9px 0;
  }
  .full .l.on {
    color: rgb(255 255 255 / 0.62);
  }
  @media (hover: hover) {
    .full button:hover {
      color: rgb(255 255 255 / 0.8);
    }
  }
  .sung {
    color: #fff;
  }
  .now {
    background: linear-gradient(90deg, #fff var(--p), rgb(255 255 255 / 0.62) var(--p));
    -webkit-background-clip: text;
    background-clip: text;
    color: transparent;
  }
  rt {
    font-size: 0.42em;
    font-weight: 700;
  }
  .now rt {
    color: rgb(255 255 255 / 0.8);
  }
  .back {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 20px;
    display: grid;
    justify-items: center;
  }
</style>
