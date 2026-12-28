<script lang="ts">
  import { ChevronDown, Volume2, VolumeX } from '@lucide/svelte';
  import { untrack } from 'svelte';
  import { t } from '@/lib/i18n';
  import type { TakeSession } from '@/lib/take/session.svelte';
  import { MAX_DELAY, MAX_LEVEL, MAX_VOICE } from '@/lib/take/settings';
  import Avatar from '@/lib/ui/Avatar.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import { PRESETS } from '@/lib/ui/voice-fx/fx';
  import Pick from '../../settings/Pick.svelte';
  import Align from './Align.svelte';
  import Group from './Group.svelte';
  /** Volume, and each person's timing and effects. */
  let { session: s }: { session: TakeSession } = $props();
  const take = untrack(() => s.take),
    levels = $derived(s.choices.levels),
    singers = take.voices.map((v) => {
      const p = take.performances.find((x) => x.id === v.performance_id),
        profile = take.profiles.find((x) => x.id === p?.profile_id) ?? null,
        c = untrack(() => s.voice(v.performance_id));
      return {
        id: v.performance_id,
        more: take.voices.length < 3 || c.delay !== 0 || c.fx !== 'same',
        profile,
        name: profile?.name ?? t('profile.guest'),
      };
    });
  /** Expanded singers. Changing a value does not collapse them. */
  const shown = $state(Object.fromEntries(singers.map((x) => [x.id, x.more])));
  const percent = (v: number) => `${Math.round(v * 100)}%`,
    ms = (v: number) => `${v > 0 ? '+' : v < 0 ? '−' : ''}${Math.abs(v)} ms`;
  const effects = $derived([
    { value: 'same' as const, label: t('take.same') },
    ...PRESETS.map((p) => ({
      value: p,
      label: p === 'off' ? t('take.fx_off') : t(`stage.fx.preset.${p}`),
    })),
  ]);
</script>

<Group title={t('take.sound')}>
  {#each ['instrumental', 'backing', 'lead'] as const as k (k)}<Slider
      label={t(`take.${k}`)}
      max={MAX_LEVEL}
      format={percent}
      value={levels[k]}
      oninput={(v) => s.levels({ [k]: v })}
    />{/each}
  {#if take.fill.length}<Toggle
      label={t('take.fill')}
      checked={levels.fill}
      onchange={(fill) => s.levels({ fill })}
    />{/if}
  <h3>{t('take.singers')}</h3>
  {#each singers as x (x.id)}{const v = $derived(s.voice(x.id))}
    <div class="who">
      <Avatar profile={x.profile} size={40} />
      <div class={['vol', { mute: v.mute }]}>
        <Slider
          label={x.name}
          max={MAX_VOICE}
          format={percent}
          value={v.level}
          oninput={(level) => s.setVoice(x.id, { level, mute: false })}
        />
      </div>
      <IconButton
        label={t(v.mute ? 'take.unmute' : 'take.mute', { name: x.name })}
        pressed={v.mute}
        onclick={() => s.setVoice(x.id, { mute: !v.mute })}
      >
        {#if v.mute}<VolumeX size={20} />{:else}<Volume2 size={20} />{/if}
      </IconButton>
      <details bind:open={shown[x.id]}>
        <summary
          aria-label="{x.name}{t('common.sep.colon')}{t('take.delay')}{t('common.sep.and')}{t(
            'take.effect',
          )}"
        >
          {t('take.delay')}{t('common.sep.and')}{t('take.effect')}<ChevronDown size={18} />
        </summary><Slider
          label={t('take.delay')}
          min={-MAX_DELAY}
          max={MAX_DELAY}
          step={10}
          format={ms}
          value={v.delay}
          oninput={(delay) => s.setVoice(x.id, { delay })}
        /><small>{t('take.delay_hint')}</small><Align session={s} id={x.id} {ms} />
        <div class="fx">
          <span>{t('take.effect')}</span><Pick
            label={t('take.effect_of', { name: x.name })}
            value={v.fx}
            options={effects}
            onchange={(fx) => s.setVoice(x.id, { fx })}
          />
        </div>
      </details>
    </div>{/each}
</Group>

<style>
  h3 {
    margin: 22px 0 14px;
    font-size: var(--t-sm);
    font-weight: 700;
    color: var(--ink-2);
  }
  small {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  summary {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 44px;
    font-size: var(--t-sm);
    font-weight: 700;
    color: var(--ink-2);
    cursor: pointer;
    list-style: none;
  }
  summary::-webkit-details-marker {
    display: none;
  }
  summary:hover {
    color: var(--ink);
  }
  summary :global(svg) {
    transition: transform 0.18s var(--ease);
  }
  details[open] > summary :global(svg) {
    transform: rotate(180deg);
  }
  .who {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    gap: 0 14px;
    align-items: center;
  }
  .who + .who {
    margin-top: 14px;
  }
  .who details {
    grid-column: 2 / -1;
    padding-bottom: 6px;
  }
  .fx {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-top: 10px;
    font-size: var(--t-sm);
    font-weight: 700;
  }
  .fx > span {
    flex: none;
  }
  .vol :global(label > span) {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mute {
    opacity: 0.45;
  }
</style>
