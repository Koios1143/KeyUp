<!--
  Live ranking when singing together. Singers see only names and scores; watchers also see avatars.
-->
<script lang="ts">
  import { flip } from 'svelte/animate';
  import type { Part } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { room as live } from '@/lib/state/room.svelte';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import { motion } from '@/lib/ui/motion';
  import type { Stage } from '../stage.svelte';
  import { ranked } from './rank';
  let {
    stage,
    colors,
    room,
  }: {
    /** Usable height in px. With many people each row gets shorter */
    room: number;
    stage: Stage;
    colors: Record<Part, string>;
  } = $props();
  // Reordering once a second is enough, otherwise close scores keep jumping.
  let order = $state.raw<{ x: Stage['singers'][number]; rank: number; score: number | null }[]>([]);
  const make = () => {
    order = ranked([...stage.singers], (s) => {
      const v = stage.live[s.part]?.total;
      return v === undefined ? null : Math.round(v * 10) / 10;
    });
  };
  $effect(() => {
    void stage.singers;
    make();
    const id = setInterval(make, 1000);
    return () => clearInterval(id);
  });
</script>

<ol
  class={{ faces: stage.watching }}
  style:--row="{Math.max(20, room / Math.max(1, order.length))}px"
  data-skin="board"
  aria-label={t('together.ranking')}
>
  {#each order as e (e.x.part)}{const me = $derived(e.x.memberId === live.memberId)}{const v =
      $derived(stage.live[e.x.part]?.total)}
    <li
      class={{ me }}
      style:color={me ? colors[e.x.part] : undefined}
      animate:flip={{ duration: motion() === 'full' ? 320 : 0 }}
    >
      <span class="num">{e.rank}</span>{#if stage.watching}<span
          class="face"
          style:--c={colors[e.x.part]}
        >
          <Avatar profile={e.x.profile} size={64} />
        </span>{/if}<span class="cut">{me ? t('together.you') : stage.name(e.x)}</span><b
        class="num"
      >
        {v === undefined ? '–' : v.toFixed(1)}
      </b>
    </li>
  {/each}
</ol>

<style>
  ol {
    --h: min(var(--row), calc(38px * var(--scale)));
    width: calc(230px * var(--scale));
    font-size: min(calc(20px * var(--scale)), calc(var(--h) * 0.64));
    font-weight: 700;
    text-shadow: 0 1px 10px rgb(0 0 0 / 0.75);
  }
  li {
    display: grid;
    grid-template-columns: 1.1em minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.4em;
    height: var(--h);
    line-height: 1.2;
    color: rgb(255 255 255 / 0.82);
    transition: height 0.28s var(--ease);
  }
  b {
    text-align: right;
  }
  .me {
    font-size: 1.1em;
    font-weight: 900;
  }
  .faces {
    --h: min(var(--row), calc(44px * var(--scale)));
    width: calc(270px * var(--scale));
    font-size: min(calc(20px * var(--scale)), calc(var(--h) * 0.58));
  }
  .faces li {
    grid-template-columns: 1.1em auto minmax(0, 1fr) auto;
    color: #fff;
    gap: 0.5em;
  }
  .face {
    width: calc(var(--h) * 0.74);
    height: calc(var(--h) * 0.74);
    border-radius: 50%;
    box-shadow: 0 0 0 2px var(--c);
    overflow: hidden;
    display: grid;
  }
  .face > :global(*) {
    width: 100% !important;
    height: 100% !important;
    font-size: calc(var(--h) * 0.34) !important;
  }
</style>
