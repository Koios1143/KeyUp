<script lang="ts">
  import { AudioLines } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import { isReaction, REACTIONS } from '@/lib/rtc/reactions';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import type { Stage } from '../stage.svelte';
  let { stage, low = false }: { stage: Stage; low?: boolean } = $props();
</script>

<ul class={{ low }} role="status" aria-live="polite">{#each stage.notices as n (n.id)}<li>{#if n.kind === 'reaction'}{const Icon = $derived(isReaction(n.text) ? REACTIONS[n.text] : null)}{#if Icon}<Icon size="2em" role="img" aria-label={isReaction(n.text) ? t(`remote.reaction.${n.text}`) : n.text} />{:else}<span class="em">{n.text}</span>{/if}{#if n.who}<span>{n.who.name}</span>{/if}{:else if n.kind === 'tune'}<span class="num">{n.text}</span>{:else if n.kind === 'guard'}<AudioLines size="1.2em" aria-hidden="true" /><span>{n.text}</span>{:else}{#if n.who}<Avatar profile={n.who} size={32} />{/if}<span class="cut">{n.who ? t('stage.queued', { name: n.who.name, title: n.text }) : t('stage.queued_anon', { title: n.text })}</span>{/if}</li>{/each}</ul>

<style>
  ul { position: absolute; z-index: 5; top: max(3.4vh, 14px); left: 50%; translate: -50%; display: grid; gap: 8px; justify-items: center; max-width: min(36vw, 900px); pointer-events: none; } .low { top: 17vh; max-width: 92vw; } li { display: flex; align-items: center; gap: 10px; max-width: 100%; font-weight: 700; font-size: var(--tv); text-shadow: 0 1px 10px rgb(0 0 0 / .7); animation: in .25s var(--ease); } .em { font-size: 2em; line-height: 1.1; text-shadow: none; }
  @keyframes in { from { transform: translateY(-12px); opacity: 0; } }
</style>
