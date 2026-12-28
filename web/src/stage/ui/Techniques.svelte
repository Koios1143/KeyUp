<!-- How many times each technique has been used so far in this song. -->
<script lang="ts">
  import type { TechniqueStyle } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import TechniqueMark from '@/lib/ui/TechniqueMark.svelte';
  import { SHOWN, type Shown } from '../chart/hits';
  export type Tally = {
    id: string;
    /** With several people, told apart by singer color */
    color: string | null;
    n: Record<Shown, number>;
  };
  let {
    list,
    look,
    column = false,
    left = false,
  }: { list: Tally[]; look: TechniqueStyle; column?: boolean; left?: boolean } = $props();
</script>

<div class={{ column, left }}>
  {#each list as s (s.id)}<ul style:color={s.color} class={{ own: s.color }}>
      {#each SHOWN as k (k)}<li aria-label="{t(`stage.technique.${k}`)} {s.n[k]}">
          <TechniqueMark kind={k} {look} /><b class="num">{s.n[k]}</b>
        </li>{/each}
    </ul>{/each}
</div>

<style>
  div {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 0.2em 1.6em;
    font-size: var(--tv);
    line-height: 1.2;
    text-shadow: 0 1px 8px rgb(0 0 0 / 0.7);
    pointer-events: none;
  }
  .left {
    justify-content: flex-start;
  }
  ul {
    display: flex;
    gap: 0.9em;
  }
  .column ul {
    flex-direction: column;
    gap: 0.3em;
  }
  .own {
    padding-left: 0.6em;
    border-left: 4px solid;
  }
  li {
    display: flex;
    align-items: center;
    gap: 0.35em;
  }
  li > :global(svg) {
    width: 1.35em;
    height: 1.35em;
    flex: none;
  }
  b {
    color: var(--ink);
    font-weight: 700;
    min-width: 1.2em;
  }
  .column b {
    text-align: right;
  }
</style>
