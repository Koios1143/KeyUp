<script lang="ts">
  import { t } from '../i18n';
  import { prefs } from '../state/prefs.svelte';
  import { READING_LANGS } from './reading';
  /** Choose which languages show readings above the words. */
  let { label }: { label: string } = $props();
  const on = $derived(prefs.ui.lyrics.ruby);
  function set(l: (typeof READING_LANGS)[number], yes: boolean) {
    prefs.ui.lyrics.ruby = READING_LANGS.filter((x) => (x === l ? yes : on.includes(x)));
    prefs.save();
  }
</script>

<div role="group" aria-label={label}>
  {#each READING_LANGS as l (l)}<label>
      <input
        type="checkbox"
        checked={on.includes(l)}
        onchange={(e) => set(l, e.currentTarget.checked)}
      /><span>{t(`common.lang.${l}`)}<small>{t(`settings.look.reading.${l}`)}</small></span>
    </label>{/each}
</div>

<style>
  div {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, calc(170px * var(--scale))), 1fr));
    gap: 8px 20px;
    width: 100%;
  }
  label {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: var(--ctl);
    cursor: pointer;
    font-weight: 700;
  }
  input {
    flex: none;
    width: 20px;
    height: 20px;
    margin: 0;
    accent-color: var(--accent);
  }
  small {
    display: block;
    font-size: var(--t-xs);
    font-weight: 500;
    color: var(--ink-2);
  }
</style>
