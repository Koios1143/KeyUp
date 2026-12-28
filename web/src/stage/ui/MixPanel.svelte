<script lang="ts">
  import type { Mix } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { clock } from '@/lib/ui/format';
  import GuideVoice from '@/lib/ui/GuideVoice.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  let {
    from,
    ona,
    onb,
    onclear,
    onmic,
    simple,
    can,
    loops = true,
  }: {
    /** Whether a loop can be set, which affects everyone */
    loops?: boolean;
    can: boolean;
    simple: boolean;
    onmic: () => void;
    from: number | null;
    ona: () => void;
    onb: () => void;
    onclear: () => void;
  } = $props();
  const tr = $derived(room.transport),
    stems = $derived(room.current?.song.stems ?? {}),
    has = $derived({
      instrumental: true,
      lead: !!(stems.lead || stems.vocals),
      backing: !!stems.backing,
      mic: true,
    }),
    loop = $derived(tr?.loop_ms ?? null);
  let wait: ReturnType<typeof setTimeout> | undefined,
    draft = $state<Mix | null>(null);
  const set = (k: keyof Mix, v: number) => {
      if (!tr) return;
      draft = { ...$state.snapshot(draft ?? tr.mix), [k]: v };
      clearTimeout(wait);
      wait = setTimeout(() => {
        if (draft) room.send({ type: 'set_mix', mix: $state.snapshot(draft) });
        draft = null;
      }, 50);
    },
    pct = (v: number) => `${Math.round(v * 100)}%`;
</script>

{#if tr}
  {#if !can}<p class="dim">{t('stage.dock.not_yours')}</p>{/if}
  {#each ['instrumental', 'lead', 'backing', 'mic'] as const as k (k)}{#if has[k]}<Slider
        label={k === 'instrumental' && !stems.instrumental
          ? t('stage.dock.music')
          : t(`common.${k}`)}
        value={(draft ?? tr.mix)[k]}
        min={0}
        max={1.2}
        disabled={!can}
        format={pct}
        oninput={(v) => set(k, v)}
      />{/if}{/each}
  <GuideVoice disabled={!can} />
  {#if simple}<p class="dim">{t('stage.dock.simple_hint')}</p>{:else if !has.lead}<p class="dim">
      {t('stage.dock.no_stems')}
    </p>{/if}
  <div class="fx"><Button onclick={onmic}>{t('stage.dock.mic')}</Button></div>
  {#if has.lead}<Toggle
      label={t('stage.dock.fill')}
      hint={t('stage.dock.fill_hint')}
      disabled={!can}
      checked={tr.fill_in}
      onchange={(on) => room.send({ type: 'set_fill_in', on })}
    />{/if}
  {#if loops}<div class="loop" role="group" aria-label={t('stage.dock.loop')}>
      <b>
        {t('stage.dock.loop')}<small class="num">
          {#if loop}{clock(loop[0])}–{clock(loop[1])}{:else if from !== null}{t(
              'stage.dock.loop_from',
              { a: clock(from) },
            )}{/if}
        </small>
      </b>
      <span>
        {#if loop || from !== null}<Button variant="ghost" onclick={onclear}>
            {t('stage.dock.loop_off')}
          </Button>{/if}{#if !loop}<Button onclick={from === null ? ona : onb}>
            {from === null ? t('stage.dock.loop_a') : t('stage.dock.loop_b')}
          </Button>{/if}
      </span>
    </div>{/if}
{/if}

<style>
  p {
    font-size: var(--t-sm);
    padding: 6px 0;
  }
  .fx {
    padding: 8px 0 6px;
  }
  .loop {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-height: 60px;
  }
  .loop span {
    display: flex;
  }
  b {
    font-weight: 700;
  }
  small {
    display: block;
    font-size: var(--t-xs);
    font-weight: 500;
    color: var(--ink-2);
  }
</style>
