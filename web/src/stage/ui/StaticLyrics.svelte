<script lang="ts">
  import type { Line } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { skin } from '@/lib/state/skin.svelte';
  /** Untimed lyrics: listed in full, scrolled by the user. */
  let {
    lines,
    low = 0,
    el = $bindable(),
  }: { lines: Line[]; low?: number; el?: HTMLElement } = $props();
  const text = (l: Line) => l.tokens.map((x) => x.text).join('');
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div
  class="static"
  bind:this={el}
  tabindex="0"
  role="region"
  aria-label={t('stage.static_label')}
  style:--k={skin.look.lyrics.scale}
  style:bottom="calc({low}px + 2vh)"
>
  {#each lines as l (l.id)}<p class={{ bg: l.background }}>
      {text(l) ||
        '\u00a0'}{#if skin.look.lyrics.translation && l.translations[skin.look.lyrics.translation]}<small>
          {l.translations[skin.look.lyrics.translation]}
        </small>{/if}
    </p>{/each}
</div>

<style>
  .static {
    position: absolute;
    inset: 14vh 6vw 4vh;
    overflow: auto;
    overscroll-behavior: contain;
    padding: 2vh 0 24vh;
    scrollbar-width: thin;
    user-select: text;
    -webkit-user-select: text;
    mask-image: linear-gradient(transparent, #000 5%, #000 88%, transparent);
    outline-offset: -2px;
    transition: bottom 0.28s var(--ease);
  }
  p {
    font-size: calc(clamp(22px, 3.1vw, 88px) * var(--k));
    font-weight: 900;
    line-height: 1.5;
    text-shadow: 0 1px 10px rgb(0 0 0 / 0.7);
    overflow-wrap: anywhere;
  }
  .bg {
    font-size: calc(clamp(18px, 2.1vw, 60px) * var(--k));
    color: var(--ink-2);
  }
  small {
    display: block;
    font-size: 0.42em;
    font-weight: 500;
    color: var(--ink-2);
  }
</style>
