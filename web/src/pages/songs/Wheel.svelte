<script lang="ts">
  import { Plus } from '@lucide/svelte';
  import { untrack } from 'svelte';
  import type { Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import { motion } from '@/lib/ui/motion';
  import { canImport } from '../import/allowed';
  import Decide from './Decide.svelte';
  import { heads, nameOf } from './groups';
  import KeyPick from './KeyPick.svelte';
  import Length from './Length.svelte';
  import { lib } from './library.svelte';
  import { look } from './look';
  import Row from './Row.svelte';

  let { onconfirm, song, key = $bindable(0), chorus = $bindable(false), roomy = $bindable(false), cover = $bindable() }: { onconfirm: (s: Song) => void; song: Song | undefined; key?: number; chorus?: boolean; /** 選中的列已展開 */ roomy?: boolean; /** 選中歌曲的封面，開始演唱時移動到舞台 */ cover?: HTMLElement } = $props();
  let h = $state(800), w = $state(900), rem = $state(1), pos = $state(lib.index); const today = Date.now();
  const low = $derived(h < 420), open = $derived(look === 'a' && !low && w / rem >= 640 && !lib.picking); $effect(() => { roomy = open; });
  const H = $derived((low ? 60 : look === 'a' ? 80 : 88) * rem), ROW = $derived(H + (look === 'a' ? 7 : 4) * rem), BIG = $derived((low ? 84 : open ? 224 : look === 'a' ? 132 : w / rem < 820 ? 128 : 172) * rem), HEAD = $derived((low ? 34 : 46) * rem);
  const half = $derived(Math.ceil(h / 2 / ROW) + 1);
  const from = $derived(Math.max(0, Math.round(pos) - half)), to = $derived(Math.min(lib.items.length, Math.round(pos) + half + 1));
  /** 分組標題，與每一列前面累計有幾個標題。搜尋結果依相關程度排列，不分組。 */
  const titles = $derived(lib.q.trim() ? [] : heads(lib.items, lib.sort, today)), before = $derived.by(() => { let n = 0; return titles.map((x) => (x ? ++n : n)); });

  /** 排在待唱清單第幾首；0 是正在播放。 */
  const queued = $derived.by(() => { const m = new Map<string, number>(); room.queue.forEach((q, i) => { if (!m.has(q.song.id)) m.set(q.song.id, i + 1); }); if (room.current) m.set(room.current.song.id, 0); return m; });

  // 位置像彈簧一樣追著選取，停下時稍微越過再回來；拖曳時由手指控制。
  let raf = 0, last = 0, speed = 0, drag = $state(false), wheelAcc = 0;
  function step(now: number) {
    let dt = Math.min(0.05, (now - last) / 1000 || 0.016); last = now;
    if (drag) { raf = 0; speed = 0; return; }
    const m = motion(); if (m === 'off' || (Math.abs(lib.index - pos) < 0.002 && Math.abs(speed) < 0.02)) { pos = lib.index; speed = 0; raf = 0; return; }
    let p = pos; const damp = m === 'full' ? 25 : 34; for (; dt > 0; dt -= 0.004) { const d = Math.min(dt, 0.004); speed += ((lib.index - p) * 290 - speed * damp) * d; p += speed * d; } pos = p; raf = requestAnimationFrame(step);
  }
  $effect(() => { void lib.index; untrack(() => { if (!raf) { last = performance.now(); raf = requestAnimationFrame(step); } }); });
  $effect(() => () => cancelAnimationFrame(raf));
  $effect(() => { rem = parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--scale')) || 1; });

  const above = (i: number) => before[Math.max(0, Math.min(before.length - 1, i))] ?? 0;
  const at0 = $derived.by(() => { const i = Math.floor(pos), k = pos - i; return pos * ROW + (above(i) * (1 - k) + above(i + 1) * k) * HEAD; });
  function place(i: number) {
    const d = i - pos, near = Math.max(0, 1 - Math.abs(d)), dy = i * ROW + above(i) * HEAD - at0, y = h / 2 + dy + (Math.max(-1, Math.min(1, d)) * (BIG - H)) / 2, off = Math.min(1.2, Math.abs(dy) / (h / 2));
    return { y, x: look === 'a' ? off * off * 84 * rem + (1 - near) * 26 * rem : 0, h: H + near * (BIG - H), far: Math.min(1, off * (1 - near)) };
  }
  const here = $derived(place(lib.index)), settled = $derived(Math.abs(lib.index - pos) < 0.3);
  function onwheel(e: WheelEvent) { e.preventDefault(); wheelAcc += e.deltaY; const n = Math.trunc(wheelAcc / 60); if (n) { wheelAcc = 0; lib.move(Math.max(-3, Math.min(3, n))); } }
  let y0 = 0, p0 = 0, moved = false, vy = 0, ly = 0;
  function down(e: PointerEvent) { if (e.button) return; y0 = ly = e.clientY; p0 = pos; moved = false; vy = 0; }
  function moveP(e: PointerEvent) {
    if (!e.buttons || y0 < 0) return; if (!moved && Math.abs(e.clientY - y0) < 6) return;
    if (!moved) { moved = true; drag = true; (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId); }
    vy = vy * 0.6 + (e.clientY - ly) * 0.4; ly = e.clientY; pos = Math.max(-0.4, Math.min(lib.items.length - 0.6, p0 - (e.clientY - y0) / ROW));
  }
  function up() { if (!moved) return; drag = false; lib.go(Math.max(0, Math.min(lib.items.length - 1, Math.round(pos - (vy * 5) / ROW)))); if (!raf) { last = performance.now(); raf = requestAnimationFrame(step); } setTimeout(() => (moved = false)); }
  function pick(i: number) { if (moved) return; if (lib.picking) { lib.toggle(lib.items[i]); lib.go(i); } else if (i === lib.index) onconfirm(lib.items[i]); else lib.go(i); }
</script>

<div class="w" {onwheel} bind:clientWidth={w}>
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <ul bind:clientHeight={h} role="listbox" aria-label={t('common.songs')} aria-multiselectable={lib.picking} tabindex="0" aria-activedescendant={lib.song ? `opt-${lib.song.id}` : undefined} onpointerdown={down} onpointermove={moveP} onpointerup={up} onpointercancel={up}>
    {#each lib.items.slice(from, to) as s, k (s.id)}{const i = $derived(from + k)}
      <Row song={s} on={i === lib.index} {open} place={place(i)} {rem} at={queued.get(s.id)} {today} onclick={() => pick(i)} bind:cover />
    {/each}
  </ul>
  {#each titles.slice(from, to) as x, k (from + k)}{#if x}{const p = $derived(place(from + k))}<p class={['head', look]} aria-hidden="true" style:height="{HEAD}px" style:transform="translate3d({p.x}px, {p.y - p.h / 2 - HEAD}px, 0)"><span>{nameOf(x)}</span></p>{/if}{/each}
  {#if open && song && settled}<div class="open" style:transform="translate3d({here.x}px, {here.y - here.h / 2}px, 0)" style:--h="{BIG}px"><Decide {song} size={50 * rem} /><div class="set"><Length {song} bind:chorus /><KeyPick {song} bind:key /></div></div>{/if}
  {#if to === lib.items.length && !lib.q && lib.filter === 'all' && !lib.lang && !lib.picking && canImport()}{const p = $derived(place(lib.items.length))}
    <a class="more" href="/import" draggable="false" style:height="{H}px" style:transform="translate3d({p.x}px, calc({p.y}px - 50%), 0)"><span><Plus size={24 * rem} /></span>{t('songs.more_songs')}</a>{/if}
</div>

<style>
  .w { position: relative; height: 100%; overflow: hidden; } ul { height: 100%; overflow: hidden; touch-action: none; user-select: none; outline: none; cursor: grab; } ul:active { cursor: grabbing; }
  .head { position: absolute; top: 0; left: 36px; display: flex; align-items: flex-end; padding-bottom: calc(7px * var(--scale)); font-size: var(--t-sm); font-weight: 700; pointer-events: none; text-shadow: 0 1px 3px rgb(0 0 0 / .8), 0 0 14px rgb(0 0 0 / .7); }
  /* a 的標題直接壓在封面背景上，需要自己的深色底 */
  .head.a { left: calc(36px + 16px * var(--scale)); } .head.a span { padding: 2px calc(20px * var(--scale)); background: #0c0c0f; clip-path: polygon(calc(6px * var(--scale)) 0, 100% 0, calc(100% - 6px * var(--scale)) 100%, 0 100%); text-shadow: none; }
  /* 展開的內容放在選中那一列的下半部 */
  .open { position: absolute; top: 0; left: calc(24px + 82px * var(--scale) + var(--h) * .2 + 6px * var(--scale)); padding-top: calc(94px * var(--scale)); display: grid; gap: calc(12px * var(--scale)); pointer-events: none; animation: in .2s var(--ease); } .open > :global(*) { pointer-events: auto; width: fit-content; } @keyframes in { from { opacity: 0; } }
  .open :global(:is([role='group'], [role='radiogroup'])) { background: rgb(34 34 40 / .94); } .open :global(.dim) { padding: 5px 12px; border-radius: 99px; background: rgb(12 12 15 / .8); }
  .set { display: flex; flex-wrap: wrap; align-items: center; gap: 8px calc(16px * var(--scale)); margin-left: calc(-16px * var(--scale)); }
  .more { position: absolute; top: 0; left: 64px; display: flex; align-items: center; gap: calc(16px * var(--scale)); padding: 0 calc(16px * var(--scale)) 0 calc(8px * var(--scale)); color: var(--ink); font-weight: 700; text-shadow: 0 1px 12px rgb(0 0 0 / .6); } .more span { display: grid; place-items: center; height: calc(52px * var(--scale)); aspect-ratio: 1; border-radius: var(--radius); background: rgb(7 7 9 / .62); } .more:hover { text-decoration: underline; text-underline-offset: 4px; }
</style>
