<script lang="ts">
  import type { Mix } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { room } from '@/lib/state/room.svelte';
  import GuideVoice from '@/lib/ui/GuideVoice.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';

  let { disabled = false }: { disabled?: boolean } = $props();
  const KEYS: (keyof Mix)[] = ['instrumental', 'lead', 'backing', 'mic'];
  // While dragging, the value in hand wins, so that stale values broadcast back do not make the
  // slider jump.
  let mine = $state<Mix | null>(null),
    timer: ReturnType<typeof setTimeout> | undefined,
    sent = 0,
    late: ReturnType<typeof setTimeout> | undefined;
  const mix = $derived(
      mine ?? room.transport?.mix ?? { instrumental: 0.9, lead: 0, backing: 0.5, mic: 1 },
    ),
    song = $derived(room.current?.song),
    files = $derived(song?.stems ?? {}),
    has = $derived({
      instrumental: true,
      mic: true,
      lead: song?.mode !== 'simple' && !!(files.lead || files.vocals),
      backing: song?.mode !== 'simple' && !!files.backing,
    });
  function set(k: keyof Mix, v: number) {
    mine = { ...$state.snapshot(mix), [k]: v };
    clearTimeout(timer);
    clearTimeout(late);
    const send = () => {
      sent = performance.now();
      if (mine) room.send({ type: 'set_mix', mix: $state.snapshot(mine) });
    };
    if (performance.now() - sent > 90) send();
    else late = setTimeout(send, 90);
    timer = setTimeout(() => (mine = null), 900);
  }
</script>

<h2>{t('remote.mix')}</h2>
<div class="mix">
  {#each KEYS.filter((k) => has[k]) as k (k)}<Slider
      label={k === 'instrumental' && !files.instrumental ? t('stage.dock.music') : t(`common.${k}`)}
      value={mix[k]}
      max={1.2}
      step={0.01}
      format={(v) => `${Math.round(v * 100)}%`}
      {disabled}
      oninput={(v) => set(k, v)}
    />{/each}
</div>
<GuideVoice {disabled} />
{#if !has.lead && song}<p class="dim">
    {t(song.mode === 'simple' ? 'stage.dock.simple_hint' : 'stage.dock.no_stems')}
  </p>{/if}
{#if has.lead}<Toggle
    label={t('remote.fill_in')}
    hint={t('remote.fill_in_hint')}
    checked={room.transport?.fill_in ?? false}
    {disabled}
    onchange={(on) => room.send({ type: 'set_fill_in', on })}
  />{/if}

<style>
  p {
    font-size: var(--t-sm);
    padding: 6px 0;
  }
  .mix {
    display: grid;
    gap: 14px 32px;
    margin: 14px 0 6px;
  }
  @media (min-width: 560px) {
    .mix {
      grid-template-columns: 1fr 1fr;
    }
  }
</style>
