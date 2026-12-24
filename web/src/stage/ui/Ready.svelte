<script lang="ts">
  import { LogOut, Mic, Play, Settings2, SkipForward } from '@lucide/svelte';
  import { MediaQuery } from 'svelte/reactivity';
  import { api, type VocalRange } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { suggestKey } from '@/lib/state/keyfit';
  import { room } from '@/lib/state/room.svelte';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { keyText } from '@/lib/ui/format';
  import { queue } from '@/app/queue/state.svelte';
  import SharedMic from '@/app/queue/SharedMic.svelte';
  import type { QueueItem } from '@/lib/api/types';
  import Cover from '@/lib/ui/Cover.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import ProfileCard from '@/lib/ui/ProfileCard.svelte';
  import Stepper from '@/lib/ui/Stepper.svelte';
  import type { Stage } from '../stage.svelte';
  import Meter from './Meter.svelte';
  import PhoneLink from './PhoneLink.svelte';
  let { stage, onmic, onleave }: { stage: Stage; onmic: () => void; onleave: () => void } = $props();
  /** 伺服器倒數完自動開始，除非有人按了暫停。秒數是派對規則的設定，0 是不倒數。 */
  const readyMs = $derived((room.room?.party?.start_countdown_s ?? 4) * 1000), narrow = new MediaQuery('(max-width: 759px)'), low = new MediaQuery('(max-height: 500px)'); let now = $state(performance.now()), range = $state.raw<VocalRange | null>(null);
  $effect(() => { const id = setInterval(() => (now = performance.now()), 200); return () => clearInterval(id); });
  const item = $derived(room.current), song = $derived(item?.song), left = $derived(Math.ceil((readyMs - (now - stage.readyAt)) / 1000)), counting = $derived(!stage.held && left > 0 && now - stage.readyAt < readyMs), solo = $derived(stage.singers.length === 1 ? stage.singers[0].profile?.id : undefined), tr = $derived(room.transport);
  $effect(() => { const id = solo; range = null; if (id) api.stats(id).then((s) => { if (solo === id) range = s?.range ?? null; }).catch(() => {}); });
  const tip = $derived(tr?.key === 0 ? suggestKey(song?.range, range) : null), micOff = $derived(stage.micAllowed && stage.role !== 'mirror' && stage.role !== 'native'), denied = $derived(stage.st.mics.some((m) => m.status === 'denied')), note = $derived(stage.st.status === 'ready' ? (stage.noChart ? 'no_lyrics' : stage.simple ? 'simple' : !stage.scored ? 'unscored' : !stage.prep?.notes.length && !stage.prep?.said.length ? 'no_melody' : stage.engine?.kind === 'browser' && !stage.st.scoring ? 'no_score' : stage.shared && stage.singers.length > 1 ? 'shared' : null) : null);
  // 歌曲頁的封面與歌名會移動到這裡。放進畫面就通知，不等圖片下載
  $effect(() => { const id = song?.id; if (id) dispatchEvent(new CustomEvent('kara:ready-shown', { detail: { song_id: id } })); });
  const change = (x: Partial<Pick<QueueItem, 'scoring' | 'singers'>>) => { if (item) room.send({ type: 'update_item', item_id: item.id, key: null, rate: null, scoring: x.scoring ?? null, singers: x.singers ?? null }); };
  const fixed = $derived(!item || !!queue.can.edit(item)), scorable = $derived(!stage.simple && !stage.noChart && session.info?.features.scoring !== false);
  /** 要先回答瀏覽器的授權提示，倒數停下來等。 */
  const allow = () => { if (counting && stage.adjust) hold(); if (denied) onmic(); else void stage.unlock(); };
  const go = () => { void stage.unlock(); room.send({ type: 'play' }); }, hold = () => { stage.held = true; room.send({ type: 'pause' }); };
</script>

{#if item && song}
  <div class={['ready', { crowd: stage.singers.length > 2 }]}>
    <header><span class="cov"><Cover {song} /></span><div><h1>{song.title}</h1><p class="cut">{song.artist}</p></div></header>
    <ul class={{ many: stage.singers.length > 2, duo: stage.singers.length === 2 }}>
      {#each stage.singers as s (s.part)}
        <li>{#if s.profile}<ProfileCard profile={s.profile} layout="banner" size={low.current ? 'sm' : narrow.current ? 'md' : stage.singers.length > 2 ? 'lg' : 'stage'} />{:else}<b class="anon">{stage.name(s)}</b>{/if}
          {#if stage.shared && s !== stage.singers[0]}{:else if s.source === 'local' && s.mic !== undefined}<div class="lv"><Mic size={18} aria-hidden="true" /><Meter db={stage.levels[s.mic]?.db} color="var(--{s.part})" label={t('common.mic')} /></div>
          {:else if s.source === 'none' && micOff}<div class="lv">{#if stage.st.mics.some((m) => m.status === 'on')}<span class="dim">{t('stage.ready.mic_none')}</span>{:else}<Button onclick={allow}><Mic size={20} />{denied ? t('stage.ready.mic_denied') : t('stage.ready.mic_on')}</Button>{/if}</div>{/if}</li>
      {/each}
    </ul>
    <footer>
      <fieldset class="tune" disabled={!stage.adjust}><div class="kv"><span>{t('common.key')}</span><Stepper label={t('common.key')} value={tr?.key ?? 0} min={-12} max={12} format={keyText} onchange={(key) => room.send({ type: 'set_key', key })} /></div>{#if tip && stage.adjust}<Button variant="ghost" onclick={() => room.send({ type: 'set_key', key: tip })}>{t('stage.ready.suggest', { key: keyText(tip) })}</Button>{/if}<div class="kv"><span>{t('common.rate')}</span><Stepper label={t('common.rate')} value={Math.round((tr?.rate ?? 1) * 100)} min={50} max={150} step={5} format={(v) => `${v}%`} onchange={(v) => room.send({ type: 'set_rate', rate: v / 100 })} /></div></fieldset>
      {#if scorable || (stage.role !== 'mirror' && item.singers.length > 1)}<div class="sw">{#if scorable}<Toggle label={t('stage.ready.scoring')} checked={item.scoring} disabled={fixed} onchange={(scoring) => change({ scoring })} />{/if}{#if stage.role === 'host' && room.room?.mode === 'local' && item.singers.length > 1 && !room.room.shared_mic && !room.room.mics.some((m) => m.enabled)}<Toggle label={t('queue.share_mic')} checked={stage.shared} onchange={(on) => (stage.sharedFor = on ? item.id : null)} />{:else}<SharedMic singers={item.singers} disabled={fixed} onchange={(singers) => change({ singers })} />{/if}</div>{/if}
      <div class="go"><span data-primary><Button variant="primary" disabled={!stage.adjust} onclick={go}><Play size={20} fill="currentColor" />{t('stage.ready.start')}</Button></span>{#if counting && stage.adjust}<Button onclick={hold}>{t('stage.ready.wait')}</Button>{/if}<IconButton label={t('common.skip')} onclick={() => room.send({ type: 'skip' })}><SkipForward /></IconButton>{#if stage.role === 'host'}<PhoneLink {stage} onopen={() => { if (counting && stage.adjust) hold(); }} />{/if}<IconButton label={t('stage.dock.mic')} onclick={onmic}><Settings2 /></IconButton></div>
      <p class={['num', denied ? 'warn' : 'dim']} role="status">{#if denied}{t('stage.ready.mic_blocked')}{:else if stage.st.status === 'loading' && stage.st.loaded < 1}{t('stage.ready.loading', { n: Math.round(stage.st.loaded * 100) })}{:else if counting}{t('stage.ready.starting', { n: left })}{:else if note}{t(`stage.ready.${note}`)}{:else}{t('stage.ready.waiting')}{/if}{#if counting && note && !denied}。{t(`stage.ready.${note}`)}{/if}</p>
    </footer>
    <span class="out"><Button variant="ghost" onclick={onleave}><LogOut size={20} />{t('stage.leave')}</Button></span>
  </div>
{/if}

<style>
  /* 封面與歌名先到位，名片與控制項再依序從右邊進來 */
  .ready > ul > li { animation: ready-in .6s .22s var(--ease) both; } .ready > ul > li:nth-child(2) { animation-delay: .29s; } .ready > ul > li:nth-child(n + 3) { animation-delay: .36s; } .ready > footer { animation: ready-in .6s .4s var(--ease) both; } .out { animation: ready-fade .4s .5s both; }
  @keyframes ready-in { from { opacity: 0; translate: 90px 0; } } @keyframes ready-fade { from { opacity: 0; } } :global(.calm-motion) .ready :is(li, footer) { animation-name: ready-fade; }
  .ready { position: absolute; inset: 0; overflow: auto; display: grid; align-content: safe center; gap: clamp(20px, 4.4vh, 72px); padding: clamp(20px, 4vh, 90px) clamp(20px, 6vw, 220px); } h1 { font-size: clamp(34px, 5.6vw, 170px); line-height: 1.1; overflow-wrap: anywhere; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; } .crowd { gap: clamp(14px, 2.8vh, 56px); } .crowd h1 { font-size: clamp(30px, 3.6vw, 110px); padding-right: 140px; } header { display: flex; align-items: center; gap: clamp(16px, 2.6vw, 64px); min-width: 0; } header > div { min-width: 0; } .cov { width: clamp(72px, min(20vh, 24vw), 420px); flex: none; view-transition-name: song-cover; } h1 { view-transition-name: song-title; } .crowd .cov { width: clamp(64px, 12vh, 260px); } header p { font-size: clamp(18px, 1.9vw, 52px); color: var(--ink-2); margin-top: .3em; } .sw { display: flex; flex-wrap: wrap; gap: 0 32px; } .warn { color: var(--warn); font-weight: 700; }
  ul { display: flex; flex-wrap: wrap; gap: clamp(14px, 2vw, 40px); } li { display: grid; grid-template-columns: minmax(0, 100%); gap: 12px; justify-items: stretch; max-width: 100%; } .many { display: grid; grid-template-columns: repeat(2, minmax(0, max-content)); } .many > li > :global(.card) { max-width: 100%; } .duo { display: grid; grid-template-columns: repeat(2, minmax(0, max-content)); } .duo > li { min-width: 0; } .duo > li > :global(.card) { max-width: 100%; } .lv { display: flex; align-items: center; gap: 10px; min-height: var(--ctl); } .lv > :global([role='meter']) { flex: 1; } .anon { font-size: var(--t-xl); font-weight: 900; min-width: 240px; }
  footer { display: flex; flex-wrap: wrap; align-items: center; gap: 14px 28px; } .tune, .go { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; } .kv { display: flex; align-items: center; gap: 10px; font-weight: 700; } .out { position: absolute; right: 16px; top: 16px; } footer p { flex-basis: 100%; min-height: 1.5em; }
  /* 三或四個人時名片依螢幕縮放，兩排都放得下；字的下限 --floor 在 View 設定 */
  @media (min-width: 900px) and (min-height: 600px) { .many > li > :global(.card) { --w: min(33.4vw, 60vh); } }
  @media (max-width: 759px) { ul, .many, .duo { display: grid; grid-template-columns: minmax(0, 1fr); } .go { order: -1; gap: 8px; } .tune { width: 100%; } .kv { width: 100%; justify-content: space-between; } .ready { align-content: start; padding-top: 56px; } }
  @media (max-height: 500px) { .ready { gap: 12px; padding-block: 12px; align-content: start; } h1 { font-size: 30px; -webkit-line-clamp: 1; line-clamp: 1; } header p { font-size: 16px; margin: 0; } ul, .many, .duo { display: flex; flex-wrap: nowrap; } li { max-width: 300px; gap: 6px; } .cov { width: 56px; } header > div { display: flex; align-items: baseline; gap: 14px; } footer { gap: 8px 20px; } footer p { flex-basis: auto; } }
  fieldset { border: 0; padding: 0; margin: 0; min-width: 0; }
</style>
