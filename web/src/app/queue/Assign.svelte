<!-- Assign each line yourself: select lines, then tap who sings them. -->
<script lang="ts">
  import { UsersRound } from '@lucide/svelte';
  import { api, type Chart, type SingerSlot } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { skin } from '@/lib/state/skin.svelte';
  import { singerColors } from '@/stage/render/colors';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Sheet from '@/lib/ui/Sheet.svelte';
  import { alternate, assign } from './queue';

  let {
    open = $bindable(false),
    id,
    title,
    singers,
    plan,
    onchange,
  }: {
    open?: boolean;
    id: string;
    title: string;
    singers: SingerSlot[];
    plan: string;
    onchange: (plan: string) => void;
  } = $props();
  let chart = $state.raw<Chart | null>(null),
    failed = $state(false),
    sel = $state.raw(new Set<number>()),
    last = -1;
  $effect(() => {
    if (!open) return;
    sel = new Set();
    last = -1;
    const want = id;
    if (chart?.song_id === want) return;
    chart = null;
    failed = false;
    api.chart(want).then(
      (c) => {
        if (id === want) chart = c;
      },
      () => {
        if (id === want) failed = true;
      },
    );
  });
  const colors = $derived(singerColors(skin.look.theme.colors, singers.length)),
    parts = $derived(singers.map((s) => s.part));
  /**
   * Before the server returns an assignment, or when it does not match the lyrics, show lines
   * taking turns, the same as the server fills in.
   */
  const now = $derived(
      chart ? (plan.length === chart.lines.length ? plan : alternate(chart.lines, parts)) : '',
    ),
    rows = $derived(
      (chart?.lines ?? []).flatMap((l, i) =>
        l.background
          ? []
          : [
              {
                i,
                text: l.tokens
                  .map((x) => x.text)
                  .join('')
                  .trim(),
              },
            ],
      ),
    );
  const whoOf = (c: string) => singers.find((s) => s.part === c);
  function pick(e: MouseEvent, i: number) {
    const s = new Set(sel);
    if (e.shiftKey && last >= 0)
      for (const r of rows) {
        if (r.i >= Math.min(last, i) && r.i <= Math.max(last, i)) s.add(r.i);
      }
    else if (!s.delete(i)) s.add(i);
    last = i;
    sel = s;
  }
  function give(c: string) {
    if (!chart || !sel.size) return;
    onchange(assign(now, chart.lines, sel, c));
    sel = new Set();
  }
</script>

<Sheet bind:open title={t('queue.cast.assign')}>
  <p class="dim">{title}</p>
  {#if chart}
    <ol>
      {#each rows as r (r.i)}{const c = $derived(now[r.i]),
          s = $derived(whoOf(c))}
        <li>
          <button
            type="button"
            class={{ on: sel.has(r.i) }}
            aria-pressed={sel.has(r.i)}
            onclick={(e) => pick(e, r.i)}
          >
            <i
              style:background={c === '*' ? colors.all : colors[s?.part ?? 'all']}
              aria-hidden="true"
            ></i><span>{r.text}</span><small class="cut">
              {c === '*' ? t('queue.cast.together') : (s?.profile?.name ?? '')}
            </small>
          </button>
        </li>{/each}
    </ol>
  {:else}<p class="dim" role="status">
      {t(failed ? 'common.cannot_connect' : 'common.loading')}
    </p>{/if}
  {#snippet footer()}
    <div class="to">
      <p role="status">
        {sel.size ? t('queue.cast.give', { n: sel.size }) : t('queue.cast.assign_hint')}
      </p>
      <div class="who">
        {#each singers as s (s.part)}<button
            type="button"
            disabled={!sel.size}
            onclick={() => give(s.part)}
          >
            <Avatar profile={s.profile} size={28} /><span class="cut">
              {s.profile?.name ?? s.part.toUpperCase()}
            </span><i style:background={colors[s.part]} aria-hidden="true"></i>
          </button>{/each}<button type="button" disabled={!sel.size} onclick={() => give('*')}>
          <UsersRound size={20} /><span>{t('queue.cast.together')}</span>
        </button>
      </div>
      <Button variant="primary" onclick={() => (open = false)}>{t('common.close')}</Button>
    </div>
  {/snippet}
</Sheet>

<style>
  ol {
    list-style: none;
    margin: 10px -12px 0;
    padding: 0;
  }
  ol button {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    min-height: 48px;
    padding: 8px 12px;
    border-radius: 10px;
    text-align: left;
  }
  ol button:hover {
    background: var(--fill);
  }
  ol .on {
    background: var(--fill-3);
  }
  ol span {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  small {
    max-width: 38%;
    color: var(--ink-2);
    font-size: var(--t-sm);
  }
  i {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    flex: none;
  }
  .to {
    width: 100%;
    display: grid;
    gap: 12px;
  }
  .to p {
    font-size: var(--t-sm);
    color: var(--ink-2);
  }
  .who {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .who button {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: var(--ctl);
    max-width: 100%;
    padding: 0 14px 0 8px;
    border-radius: 99px;
    background: var(--fill-2);
    font-weight: 700;
  }
  .who button:hover:enabled {
    background: var(--fill-3);
  }
  .who button:disabled {
    opacity: 0.45;
  }
</style>
