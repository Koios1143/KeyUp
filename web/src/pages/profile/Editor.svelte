<script lang="ts">
  import { ImagePlus, UserRound } from '@lucide/svelte';
  import { api, ApiFail, del, type Badge, type CardLayout, type Profile } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { badgeText } from '@/lib/ui/card/badges';
  import BadgeMark from '@/lib/ui/card/BadgeMark.svelte';
  import ColorPick from '@/lib/ui/card/ColorPick.svelte';
  import CropSheet from '@/lib/ui/card/CropSheet.svelte';
  import { PATTERNS, patternUrl } from '@/lib/ui/card/pattern';
  import Field from '@/lib/ui/Field.svelte';
  import ProfileCard from '@/lib/ui/ProfileCard.svelte';
  import Segmented from '@/lib/ui/Segmented.svelte';
  import SongPick from './SongPick.svelte';

  /**
   * Singer card editor. A live preview is on the left; images apply as soon as they are uploaded,
   * other fields are sent only on save.
   */
  let { me, badges, ondone }: { me: Profile; badges: Badge[]; ondone: () => void } = $props();
  // svelte-ignore state_referenced_locally
  let d = $state({
    name: me.name,
    bio: me.bio,
    title: me.title ?? '',
    card: { ...$state.snapshot(me.card), favorite_song: me.card.favorite_song ?? null },
  });
  let busy = $state(false),
    error = $state<string | null>(null),
    kind = $state<'avatar' | 'banner'>('avatar'),
    file = $state<File | null>(null),
    picker = $state<HTMLInputElement>();
  const got = $derived(badges.filter((b) => b.earned_at)),
    preview = $derived<Profile>({
      ...me,
      name: d.name.trim() || me.name,
      title: d.title || null,
      card: d.card,
    });
  const layouts = (['banner', 'portrait', 'compact'] as CardLayout[]).map((value) => ({
    value,
    label: t(`profile.layout.${value}`),
  }));
  const flip = (id: string) =>
    (d.card.badges = d.card.badges.includes(id)
      ? d.card.badges.filter((x) => x !== id)
      : [...d.card.badges, id].slice(0, 3));
  const choose = (k: typeof kind) => {
    kind = k;
    picker?.click();
  };
  const say = (e: unknown) => t(`error.${e instanceof ApiFail ? e.code : 'internal'}`);

  async function upload(b: Blob) {
    try {
      const p = await (kind === 'avatar' ? api.putAvatar(b) : api.putBanner(b));
      if (session.me) session.me.profile = p;
      toast(t('profile.edit.image_saved'));
    } catch (e) {
      toast(say(e), 'bad');
      throw e;
    }
  }
  async function drop(k: typeof kind) {
    try {
      const p = await del<Profile>(`/me/${k}`);
      if (session.me) session.me.profile = p;
    } catch (e) {
      toast(say(e), 'bad');
    }
  }
  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (!d.name.trim()) return void (error = t('profile.login.name_need'));
    busy = true;
    error = null;
    try {
      session.me = await api.patchMe({
        profile: {
          name: d.name.trim(),
          bio: d.bio.trim(),
          title: d.title || null,
          card: $state.snapshot(d.card),
        },
      });
      toast(t('profile.edit.saved'));
      ondone();
    } catch (x) {
      if (x instanceof ApiFail && x.code === 'conflict') error = t('profile.edit.name_taken');
      else toast(say(x), 'bad');
    }
    busy = false;
  }
</script>

{#snippet act()}<Button type="submit" variant="primary" {busy}>
    {t('profile.edit.save')}
  </Button><Button variant="ghost" onclick={ondone}>{t('common.cancel')}</Button>{/snippet}

<form onsubmit={save}>
  <div class="live">
    <div class="stick">
      <ProfileCard profile={preview} size={d.card.layout === 'portrait' ? 'md' : 'lg'} />
      <div class="img">
        <Button onclick={() => choose('avatar')}>
          <UserRound size={20} />{t('profile.edit.avatar')}
        </Button><Button onclick={() => choose('banner')}>
          <ImagePlus size={20} />{t('profile.edit.banner')}
        </Button>
        {#if me.avatar}<Button variant="ghost" onclick={() => drop('avatar')}>
            {t('profile.edit.avatar_off')}
          </Button>{/if}{#if me.banner}<Button variant="ghost" onclick={() => drop('banner')}>
            {t('profile.edit.banner_off')}
          </Button>{/if}
      </div>
      <div class="act side">{@render act()}</div>
    </div>
  </div>
  <div class="f">
    <h1>{t('profile.edit.title')}</h1>
    <Field
      label={t('profile.edit.name')}
      bind:value={d.name}
      maxlength={24}
      autocomplete="off"
      {error}
    />
    <fieldset>
      <legend>{t('profile.edit.color')}</legend><ColorPick bind:value={d.card.color} />
    </fieldset>
    <fieldset>
      <legend>{t('profile.edit.pattern')}</legend>
      <div class="pats" role="radiogroup" aria-label={t('profile.edit.pattern')}>
        {#each PATTERNS as p (p)}<label class={{ on: d.card.pattern === p }}>
            <input
              class="sr"
              type="radio"
              name="pattern"
              value={p}
              bind:group={d.card.pattern}
            /><span style:background-image="url('{patternUrl(p, d.card.color, me.id, 1.8)}')"
            ></span>{t(`profile.pattern.${p}`)}
          </label>{/each}
      </div>
      {#if me.banner}<p class="hint">{t('profile.edit.pattern_off')}</p>{/if}
    </fieldset>
    <fieldset>
      <legend>{t('profile.edit.layout')}</legend><Segmented
        label={t('profile.edit.layout')}
        options={layouts}
        bind:value={d.card.layout}
      />
    </fieldset>
    <label class="sel">
      <span>{t('profile.edit.title_badge')}</span><select bind:value={d.title}>
        <option value="">{t('profile.edit.no_title')}</option>{#each got as b (b.id)}<option
            value={b.id}
          >
            {badgeText(b).name}
          </option>{/each}
      </select>
    </label>
    <fieldset>
      <legend>{t('profile.edit.badges')}<small>{t('profile.edit.badges_hint')}</small></legend>
      {#if got.length}<div class="bs">
          {#each got as b (b.id)}{const on = $derived(d.card.badges.includes(b.id))}<button
              type="button"
              aria-pressed={on}
              disabled={!on && d.card.badges.length >= 3}
              title={badgeText(b).name}
              aria-label={badgeText(b).name}
              onclick={() => flip(b.id)}
            >
              <BadgeMark id={b.id} />
            </button>{/each}
        </div>{:else}<p class="hint">{t('profile.edit.badges_none')}</p>{/if}
    </fieldset>
    <div><SongPick bind:value={d.card.favorite_song} /></div>
    <label class="bio">
      <span>{t('profile.edit.bio')}</span><textarea rows="3" maxlength="300" bind:value={d.bio}
      ></textarea><small>{t('profile.edit.bio_hint')}</small>
    </label>
    <div class="act bar">{@render act()}</div>
  </div>
</form>
<input
  bind:this={picker}
  hidden
  type="file"
  accept="image/*"
  onchange={(e) => {
    file = e.currentTarget.files?.[0] ?? null;
    e.currentTarget.value = '';
  }}
/>
<CropSheet
  bind:file
  width={kind === 'avatar' ? 512 : 1500}
  height={kind === 'avatar' ? 512 : 500}
  onsave={upload}
/>

<style>
  form {
    display: grid;
    grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr);
    gap: clamp(32px, 5vw, 88px);
  }
  .stick {
    position: sticky;
    top: calc(var(--nav-h) + 32px);
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 18px;
    justify-items: start;
  }
  .img {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  .f {
    display: grid;
    gap: 28px;
  }
  fieldset {
    border: 0;
    margin: 0;
    padding: 0;
  }
  legend,
  .sel > span,
  .bio > span {
    padding: 0;
    font-weight: 700;
    margin-bottom: 8px;
  }
  small,
  .hint {
    font-size: var(--t-xs);
    color: var(--ink-2);
    font-weight: 500;
  }
  legend small {
    margin-left: 10px;
  }
  .hint {
    margin-top: 10px;
  }
  .pats {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(calc(112px * var(--scale)), 1fr));
    gap: 14px 12px;
  }
  .pats label {
    cursor: pointer;
    font-size: var(--t-sm);
    color: var(--ink-2);
    text-align: center;
  }
  .pats span {
    display: block;
    aspect-ratio: 1.8;
    border-radius: 10px;
    background-size: cover;
    margin-bottom: 6px;
  }
  .pats .on {
    color: var(--ink);
    font-weight: 700;
  }
  .pats .on span {
    outline: 3px solid var(--ink);
    outline-offset: 2px;
  }
  .pats label:has(:focus-visible) {
    outline: 2px solid #fff;
    outline-offset: 6px;
    border-radius: 8px;
  }
  .sel,
  .bio {
    display: grid;
  }
  select,
  textarea {
    min-height: 48px;
    padding: 0 14px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: #17171a;
  }
  textarea {
    padding: 12px 16px;
    resize: vertical;
    background: var(--fill);
    line-height: 1.6;
  }
  .bio small {
    margin-top: 6px;
  }
  .bs {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-left: -6px;
  }
  .bs button {
    display: grid;
    place-items: center;
    width: calc(56px * var(--scale));
    height: calc(56px * var(--scale));
    font-size: calc(40px * var(--scale));
    border-radius: 12px;
    opacity: 0.78;
    --badge: var(--ink);
  }
  .bs button:hover {
    opacity: 1;
  }
  .bs [aria-pressed='true'] {
    opacity: 1;
    background: var(--fill-2);
    --badge: var(--me);
  }
  .bs button:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .act {
    display: flex;
    gap: 10px;
  }
  .side {
    margin-top: 14px;
  }
  .bar {
    display: none;
  }
  @media (max-width: 899px) {
    form {
      grid-template-columns: minmax(0, 1fr);
    }
    .stick {
      position: static;
    }
    .side {
      display: none;
    }
    .bar {
      display: flex;
      position: sticky;
      z-index: 2;
      bottom: calc(136px + env(safe-area-inset-bottom));
      margin: 0 calc(var(--gut) * -1);
      padding: 10px var(--gut) 14px;
      background: var(--bg);
      border-top: 1px solid var(--line);
    }
    .bar::after {
      content: '';
      position: absolute;
      inset: 100% 0 auto;
      height: 72px;
      background: var(--bg);
    }
  }
  select::picker-icon {
    display: block;
    content: '▾';
    font-size: var(--t);
    color: var(--ink-2);
  }
</style>
