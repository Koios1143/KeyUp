<script lang="ts">
  import type { Badge } from '@/lib/api';
  import { lang, t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import { badgeText } from '@/lib/ui/card/badges';
  import BadgeMark from '@/lib/ui/card/BadgeMark.svelte';
  let { badges }: { badges: Badge[] } = $props();
  let all = $state(false);
  const got = $derived(
      badges.filter((b) => b.earned_at).sort((a, b) => b.earned_at! - a.earned_at!),
    ),
    next = $derived(badges.filter((b) => !b.earned_at).sort((a, b) => b.progress - a.progress));
  const day = (ms: number) => new Date(ms).toLocaleDateString(lang());
</script>

{#snippet item(b: Badge)}{const x = $derived(badgeText(b))}
  <li class={{ no: !b.earned_at }}>
    <BadgeMark id={b.id} earned={!!b.earned_at} progress={b.progress} /><span>
      <b>{x.name}</b><small>{x.desc}</small><small class="num">
        {b.earned_at
          ? t('profile.page.earned_at', { d: day(b.earned_at) })
          : b.progress >= 0.01
            ? `${Math.floor(b.progress * 100)}%`
            : ''}
      </small>
    </span>
  </li>
{/snippet}

<p class="dim num">{t('profile.page.earned', { n: got.length, all: badges.length })}</p>
{#if got.length}<ul>
    {#each all ? got : got.slice(0, 8) as b (b.id)}{@render item(b)}{/each}
  </ul>{/if}
{#if next.length}<h3>{t('profile.page.next')}</h3>
  <ul>
    {#each all ? next : next.slice(0, 4) as b (b.id)}{@render item(b)}{/each}
  </ul>{/if}
{#if badges.length > 12}<div class="more">
    <Button variant="ghost" onclick={() => (all = !all)}>
      {all ? t('profile.page.less') : t('profile.page.all', { n: badges.length })}
    </Button>
  </div>{/if}

<style>
  ul {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(calc(250px * var(--scale)), 1fr));
    gap: 26px 28px;
    margin-top: 20px;
  }
  h3 {
    margin-top: 34px;
    font-size: var(--t);
    font-weight: 700;
  }
  li {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 16px;
    align-items: center;
    --badge: var(--me);
    --badge-ink: #0b0b0d;
  }
  li > :global(svg) {
    font-size: calc(56px * var(--scale));
  }
  b,
  small {
    display: block;
  }
  b {
    font-weight: 700;
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
    line-height: 1.45;
  }
  .more {
    margin: 18px 0 0 -20px;
  }
</style>
