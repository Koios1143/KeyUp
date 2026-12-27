<!-- Relay prompt on the phone: whose turn it is now and how long until yours. -->
<script lang="ts">
  import type { QueueItem } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { myNext, nowAndNext, type Turn } from '@/lib/relay';
  import { skin } from '@/lib/state/skin.svelte';
  import { session } from '@/lib/state/session.svelte';
  import { singerColors } from '@/stage/render/colors';
  import TurnCue from './TurnCue.svelte';

  let {
    item,
    turns,
    ms,
    rate,
    playing,
  }: { item: QueueItem; turns: Turn[]; ms: number; rate: number; playing: boolean } = $props();
  const me = $derived(
      item.singers.find((s) => s.profile && s.profile.id === session.me?.profile.id)?.part ?? null,
    ),
    x = $derived(nowAndNext(turns, ms)),
    colors = $derived(singerColors(skin.look.theme.colors, item.singers.length));
  const name = (p: string) =>
    p === 'all'
      ? t('queue.cast.together')
      : (item.singers.find((s) => s.part === p)?.profile?.name ?? '');
  const mine = $derived(
      !!x && !!me && (x.now.part === me || x.now.part === 'all') && ms < x.now.end,
    ),
    at = $derived(me ? myNext(turns, ms, me) : null),
    left = $derived(at === null ? 0 : Math.ceil((at - ms) / 1000 / rate));
</script>

{#if x}
  <p class={['turn', { mine }]} style:--c={colors[me ?? 'all']} role="status">
    {#if mine}<b>{t('remote.turn.now')}</b>{:else if at !== null}<b class="num">
        {t('remote.turn.in', { n: left })}
      </b><span class="cut">{t('remote.turn.singing', { name: name(x.now.part) })}</span>
    {:else}<b class="cut">
        {t('remote.turn.singing', { name: name(x.now.part) })}
      </b>{#if x.next}<span class="cut">
          {t('stage.relay.next', { name: name(x.next.part) })}
        </span>{/if}{/if}
  </p>
  {#if me}<TurnCue {turns} {ms} {rate} {playing} mine={me} color={colors[me]} />{/if}
{/if}

<style>
  .turn {
    display: flex;
    align-items: baseline;
    gap: 12px;
    min-height: 40px;
    padding: 8px 16px;
    margin-bottom: 10px;
    border-radius: 12px;
    background: var(--fill-2);
    transition:
      background 0.2s,
      color 0.2s;
  }
  .turn b {
    flex: none;
    max-width: 100%;
    font-size: var(--t-lg);
  }
  span {
    color: var(--ink-2);
    font-size: var(--t-sm);
    min-width: 0;
  }
  .mine {
    background: var(--c);
    color: #0b0b0d;
  }
</style>
