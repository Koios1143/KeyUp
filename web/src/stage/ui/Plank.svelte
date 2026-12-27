<script lang="ts">
  import type { Snippet } from 'svelte';
  import { slab } from './slab';
  /** 等待室與成績的一列：左邊是歌手的顏色，右邊放內容。`load` 是 0–100 的載入進度，畫在最下面。 */
  let {
    color,
    name,
    load = null,
    mark,
    children,
  }: {
    color: string;
    /** 給 skin 用的名稱 */ name: string;
    load?: number | null;
    mark: Snippet;
    children: Snippet;
  } = $props();
</script>

<li data-skin={name} style:--c={color}>
  <div class="bg" {@attach slab()}>
    <span>{@render mark()}</span>{#if load !== null}<i style:width="{load}%"></i>{/if}
  </div>
  <div class="in">{@render children()}</div>
</li>

<style>
  li {
    position: relative;
    display: grid;
    grid-template-columns: var(--mark, calc(112 * var(--u))) minmax(0, 1fr);
    height: var(--row, calc(92 * var(--u)));
  }
  .bg {
    position: absolute;
    inset: 0;
    background: rgb(10 10 13 / 0.86);
  }
  span {
    position: absolute;
    inset: 0 auto 0 0;
    width: var(--mark, calc(112 * var(--u)));
    display: grid;
    place-items: center;
    overflow: hidden;
    background: var(--c);
    color: #0c0c0f;
    clip-path: polygon(0 0, 100% 0, 84% 100%, 0 100%);
    font-weight: 900;
    font-size: var(--mark-size, calc(42 * var(--u)));
    line-height: 1;
  }
  span :global(img) {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  i {
    position: absolute;
    left: 0;
    bottom: 0;
    height: calc(5 * var(--u));
    background: #fff;
    transition: width 0.3s;
  }
  .in {
    position: relative;
    grid-column: 2;
    display: flex;
    align-items: center;
    min-width: 0;
    padding: 0 calc(32 * var(--u)) 0 calc(20 * var(--u));
  }
</style>
