<script lang="ts">
  import { ChevronDown, ImagePlus, Trash2 } from '@lucide/svelte';
  import type { Lang, Line } from '@/lib/api/types';
  import { t } from '@/lib/i18n';
  import { skin } from '@/lib/state/skin.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import { backdrop, PicError } from '@/lib/take/backdrop.svelte';
  import type { TakeSession } from '@/lib/take/session.svelte';
  import { MAX_DIM, placeOf, sizeNear, type Back } from '@/lib/take/settings';
  import Button from '@/lib/ui/Button.svelte';
  import { lineLang, readings } from '@/lib/ui/reading';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import Slider from '@/lib/ui/Slider.svelte';
  import Toggle from '@/lib/ui/Toggle.svelte';
  import Group from './Group.svelte';
  /**
   * The video's appearance: shape, lyrics, background. Same as the stage when lyrics are unchanged.
   * `stuck` means this device cannot encode the current size, so open the resolution setting
   * directly.
   */
  let {
    session: s,
    lines,
    lang,
    stuck = false,
  }: { session: TakeSession; lines: Line[]; lang: Lang; stuck?: boolean } = $props();
  const look = $derived(s.choices.look),
    shapes = $derived(
      (
        [
          ['wide', t('take.wide')],
          ['square', t('take.square')],
          ['tall', t('take.tall')],
        ] as const
      ).map(([value, label]) => ({ value, label })),
    );
  // The reading for Korean is the romanization, so it is not added again when already shown.
  const tokens = $derived(
      lines.flatMap((l) => {
        const up = readings(l, lang, skin.look.lyrics);
        return lineLang(l, lang) === 'ko' && up.some(Boolean)
          ? []
          : l.tokens.map((x, i) => ({ roman: !!x.roman, up: !!up[i] }));
      }),
    ),
    hasRoman = $derived(tokens.some((x) => x.roman)),
    hasBoth = $derived(tokens.some((x) => x.roman && x.up)),
    roman = $derived(look.roman ?? skin.look.lyrics.roman);
  let input = $state<HTMLInputElement>(),
    busy = $state(false);
  const back = $derived<Back>(look.back === 'own' && !backdrop.pic ? 'auto' : look.back);
  function background(v: Back) {
    if (v === 'own' && !backdrop.pic) input?.click();
    else s.look({ back: v });
  }
  async function choose(f: File | undefined) {
    if (!f || busy) return;
    busy = true;
    try {
      const kept = await backdrop.choose(f);
      s.look({ back: 'own' });
      if (!kept) toast(t('take.back_unkept'));
    } catch (e) {
      console.warn('backdrop', e);
      toast(
        t(e instanceof PicError && e.code === 'big' ? 'take.back_big' : 'take.back_bad'),
        'bad',
      );
    } finally {
      busy = false;
    }
  }
  function remove() {
    s.look({ back: 'auto' });
    void backdrop.remove();
  }
  let open = $state(false);
  $effect(() => {
    if (stuck) open = true;
  });
</script>

<Group
  title={t('take.picture')}
  note="{shapes.find((x) => x.value === look.shape)?.label}　{look.res}p"
  bind:open
>
  <Segmented
    label={t('take.shape')}
    options={shapes}
    value={look.shape}
    onchange={(shape) => s.look({ shape })}
  />
  <div class="rows">
    <div>
      <span>{t('take.size')}</span><Segmented
        label={t('take.size')}
        options={(['small', 'medium', 'large'] as const).map((value) => ({
          value,
          label: t(`take.${value}`),
        }))}
        value={look.size ?? sizeNear(skin.look.lyrics.scale)}
        onchange={(size) => s.look({ size })}
      />
    </div>
    <div>
      <span>{t('take.place')}</span><Segmented
        label={t('take.place')}
        options={(look.shape === 'wide'
          ? (['bottom', 'middle', 'side'] as const)
          : (['bottom', 'middle'] as const)
        ).map((value) => ({ value, label: t(`take.${value}`) }))}
        value={placeOf(look)}
        onchange={(place) => s.look({ place })}
      />
    </div>
  </div>
  {#if hasRoman}<Toggle
      label={t('take.roman')}
      checked={roman}
      onchange={(roman) => s.look({ roman })}
    />{#if roman && hasBoth}<Toggle
        label={t('take.both')}
        checked={look.both}
        onchange={(both) => s.look({ both })}
      />{/if}{/if}
  <div class="rows back">
    <div>
      <span>{t('take.back')}</span>{#key back}<Segmented
          label={t('take.back')}
          options={[
            { value: 'auto', label: t('take.back_auto') },
            { value: 'blur', label: t('take.back_blur') },
            { value: 'own', label: t('take.back_own') },
          ]}
          value={back}
          onchange={background}
        />{/key}
    </div>
    {#if back === 'own'}<p>{t('take.back_hint')}</p>
      <Slider
        label={t('take.dim')}
        max={MAX_DIM}
        step={0.05}
        format={(v) => `${Math.round(v * 100)}%`}
        value={look.dim}
        oninput={(dim) => s.look({ dim })}
      />
      <div class="btns">
        <Button {busy} onclick={() => input?.click()}>
          <ImagePlus size={18} />{t('take.back_change')}
        </Button><Button variant="ghost" onclick={remove}>
          <Trash2 size={18} />{t('take.back_remove')}
        </Button>
      </div>{/if}
  </div>
  <input
    bind:this={input}
    type="file"
    accept="image/*"
    hidden
    onchange={(e) => {
      const f = e.currentTarget.files?.[0];
      e.currentTarget.value = '';
      void choose(f);
    }}
  />
  <div class="sw">
    <Toggle
      label={t('take.card')}
      checked={look.card}
      onchange={(card) => s.look({ card })}
    /><Toggle
      label={t('take.lane')}
      checked={look.lane}
      onchange={(lane) => s.look({ lane })}
    /><Toggle
      label={t('take.score')}
      checked={look.score}
      onchange={(score) => s.look({ score })}
    /><Toggle label={t('take.end')} checked={look.end} onchange={(end) => s.look({ end })} />
  </div>
  <details open={stuck}>
    <summary>{t('take.advanced')}<ChevronDown size={18} /></summary>
    <div class="adv">
      <div>
        <span>{t('take.res')}</span><Segmented
          label={t('take.res')}
          options={[
            { value: '1080', label: '1080p' },
            { value: '720', label: '720p' },
          ]}
          value={String(look.res)}
          onchange={(v) => s.look({ res: v === '720' ? 720 : 1080 })}
        />
      </div>
      <div>
        <span>{t('take.fps')}</span><Segmented
          label={t('take.fps')}
          options={[
            { value: '30', label: '30 fps' },
            { value: '60', label: '60 fps' },
          ]}
          value={String(look.fps)}
          onchange={(v) => s.look({ fps: v === '60' ? 60 : 30 })}
        />
      </div>
    </div>
  </details>
</Group>

<style>
  .rows,
  .adv {
    display: grid;
    gap: 12px;
    padding: 4px 0 0;
  }
  .rows {
    padding: 16px 0 6px;
  }
  .back {
    border-top: 1px solid var(--line);
    border-bottom: 1px solid var(--line);
    padding: 14px 0;
    margin-top: 6px;
  }
  .back p {
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .btns {
    margin-left: 0;
  }
  .rows > div,
  .adv > div {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    font-size: var(--t-sm);
    font-weight: 700;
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
</style>
