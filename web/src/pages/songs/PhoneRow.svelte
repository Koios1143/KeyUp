<!-- 手機清單的一列。 -->
<script lang="ts">
  import { Check } from '@lucide/svelte';
  import { fileUrl, type Song } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import Cover from '@/lib/ui/Cover.svelte';
  import { clock } from '@/lib/ui/format';
  import Emblem from './Emblem.svelte';
  import { difficulty } from './extra';
  import { levelColor } from './level';
  import { lib } from './library.svelte';
  import { look } from './look';
  let { song: s, onclick }: { song: Song; onclick: () => void } = $props();
  const best = $derived(lib.best.get(s.id)?.score), diff = $derived(difficulty(s)), tone = $derived(levelColor(s.difficulty ?? 1)), yes = $derived(lib.picked.has(s.id));
</script>

{#snippet level()}{#if !s.readiness.stems}<span class="lv wait">{t('songs.not_ready')}</span>{:else if diff}<span class="lv num" style:background={tone.bg} style:color={tone.ink}><span class="sr">{t('songs.difficulty')} </span>{diff.text}</span>{:else}<span class="lv wait">–</span>{/if}{/snippet}
{#snippet ck()}{#if lib.picking}<span class={['ck', { yes }]}>{#if yes}<Check size={16} strokeWidth={3} />{/if}</span>{/if}{/snippet}
<button class={look} aria-pressed={lib.picking ? yes : undefined} {onclick}>
  {#if look === 'a'}<span class="art">{#if s.cover}<img src={fileUrl(s.id, s.cover.path)} alt="" loading="lazy" decoding="async" />{:else}<i style:background={s.color ?? '#2a2a30'}></i>{/if}</span><span class="side"></span>{@render level()}{@render ck()}{:else}<span class="cv"><Cover song={s} size={72} />{@render ck()}</span>{/if}
  <span class="txt"><b class="cut">{s.title}</b><small class="num"><span class="cut">{s.artist || t('songs.no_artist')}</span><span>{clock(s.duration_ms)}</span></small></span>
  {#if best}<span class="em"><Emblem rank={best.rank} size={34} /></span>{/if}{#if look === 'b'}{@render level()}{/if}
</button>

<style>
  button { position: relative; flex: 1; min-width: 0; display: flex; align-items: center; text-align: left; } .txt { flex: 1; min-width: 0; position: relative; } b { display: block; font-size: 17px; font-weight: 700; line-height: 1.35; } small { display: flex; gap: 10px; font-size: 14px; color: rgb(255 255 255 / .8); white-space: nowrap; } .lv { display: grid; place-items: center; font-weight: 900; } .wait { background: #2b2b31; color: #d4d4da; font-size: 14px; font-weight: 700; } .em { position: relative; }
  .ck { position: absolute; display: grid; place-items: center; width: 28px; height: 28px; border-radius: 50%; border: 2px solid #fff; background: rgb(7 7 9 / .7); } .ck.yes { background: var(--accent); border-color: var(--accent); color: var(--on-accent); }
  .a { --s: 15px; height: 78px; gap: 10px; padding-right: 58px; background: #0c0c0f; overflow: hidden; } .a .art { position: absolute; inset: 0 0 0 40%; } .a img, .a i { display: block; width: 100%; height: 100%; object-fit: cover; object-position: 50% 30%; } .a .side { position: absolute; inset: 0; background: linear-gradient(90deg, #0c0c0f 40%, rgb(12 12 15 / .92) 58%, rgb(12 12 15 / .3) 84%, rgb(12 12 15 / .1)); }
  .a .lv { position: relative; align-self: stretch; width: 68px; flex: none; clip-path: polygon(0 0, 100% 0, calc(100% - var(--s)) 100%, 0 100%); font-size: 21px; padding-right: 8px; } .a .wait { font-size: 14px; } .a .ck { left: 16px; top: 24px; }
  .b { gap: 14px; padding: 7px 0; } .b .lv { min-width: 48px; height: 28px; padding: 0 8px; border-radius: 99px; font-size: 16px; } .cv { position: relative; } .cv :global(img) { object-position: 50% 30%; } .b .ck { left: 6px; top: 6px; }
</style>
