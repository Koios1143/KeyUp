<script lang="ts">
  import { Check, CircleX, LoaderCircle, TriangleAlert } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import { checkConnection, type Finding } from './check';

  /**
   * Check this device's connection and explain why. With `auto`, starts as soon as it appears;
   * `code` is the room code to join.
   */
  let { code, auto = false }: { code?: string; auto?: boolean } = $props();
  let list = $state.raw<Finding[]>([]),
    phase = $state<'idle' | 'busy' | 'done'>('idle'),
    stop: AbortController | undefined;
  const bad = $derived(list.filter((f) => f.problem));
  async function run() {
    stop?.abort();
    const me = (stop = new AbortController());
    list = [];
    phase = 'busy';
    try {
      await checkConnection({
        code,
        signal: me.signal,
        onfinding: (f) => {
          if (stop === me) list = [...list, f];
        },
      });
      if (stop === me) phase = 'done';
    } catch {
      if (stop === me) phase = list.length ? 'done' : 'idle';
    }
  }
  $effect(() => {
    if (auto) void run();
    return () => {
      stop?.abort();
      stop = undefined;
    };
  });
</script>

<div class="check">
  {#if phase === 'idle'}<p class="dim">{t('link.check.hint')}</p>
  {:else}<p role="status" class={{ dim: phase === 'busy' }}>
      {#if phase === 'busy'}<span class="spin"><LoaderCircle size={18} /></span>{t(
          'link.check.busy',
        )}{:else}<b>
          {bad.length ? t('link.check.some', { n: bad.length }) : t('link.check.fine')}
        </b>{/if}
    </p>{/if}
  {#if list.length}<ul>
      {#each list as f (f.step)}
        {const v = $derived({ v: f.value ?? '' })}
        <li class={{ bad: f.stops, warn: !!f.problem && !f.stops }}>
          {#if f.stops}<CircleX size={20} />{:else if f.problem}<TriangleAlert
              size={20}
            />{:else}<Check size={20} />{/if}
          <div>
            <b>
              {f.problem ? t(`link.check.bad.${f.problem}.l`, v) : t(`link.check.ok.${f.step}`, v)}
            </b>{const h = $derived(
              f.problem ? t(`link.check.bad.${f.problem}.h`) : t(`link.check.ok_h.${f.step}`),
            )}{#if h}<small>{h}</small>{/if}
          </div>
        </li>
      {/each}
    </ul>{/if}
  <div>
    {#if phase === 'busy'}<Button onclick={() => stop?.abort()}>
        {t('link.check.stop')}
      </Button>{:else}<Button onclick={run}>
        {phase === 'idle' ? t('link.check.go') : t('link.check.again')}
      </Button>{/if}
  </div>
</div>

<style>
  .check {
    display: grid;
    gap: 14px;
    max-width: 60ch;
  }
  p {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  ul {
    display: grid;
  }
  li {
    display: grid;
    grid-template-columns: 20px minmax(0, 1fr);
    gap: 12px;
    padding: 10px 0;
    border-top: 1px solid var(--line);
  }
  li > :global(svg) {
    margin-top: 2px;
    color: var(--ink-2);
  }
  b,
  small {
    display: block;
  }
  small {
    font-size: var(--t-sm);
    color: var(--ink-2);
    text-wrap: pretty;
  }
  .bad > :global(svg) {
    color: var(--bad);
  }
  .warn > :global(svg) {
    color: var(--warn);
  }
  .spin {
    display: grid;
    animation: turn 1s linear infinite;
  }
  @keyframes turn {
    to {
      transform: rotate(1turn);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .spin {
      animation: none;
    }
  }
</style>
