<!--
  One file slot in a skin: press to choose a file or drop one in; an existing file can be removed.
-->
<script lang="ts">
  import { Plus, X } from '@lucide/svelte';
  import type { Snippet } from 'svelte';
  import { t } from '@/lib/i18n';
  let {
    label,
    accept,
    url = null,
    note,
    busy = false,
    wide = false,
    many = false,
    show = true,
    onpick,
    onremove,
    children,
  }: {
    label: string;
    accept: string;
    /** Image URL */
    url?: string | null;
    note?: string;
    busy?: boolean;
    wide?: boolean;
    many?: boolean;
    /** Write the name below */
    show?: boolean;
    onpick: (f: File[]) => void;
    onremove?: () => void;
    /** The built-in look shown when there is no file */
    children?: Snippet;
  } = $props();
  let over = $state(false),
    el = $state<HTMLInputElement>();
</script>

<div class={['slot', { wide, over, busy }]}>
  <button
    type="button"
    disabled={busy}
    aria-label={`${label} ${t(url ? 'skin.ed.replace' : 'skin.ed.add')}`}
    onclick={() => el?.click()}
    ondragover={(e) => {
      if (e.dataTransfer?.types.includes('Files')) {
        e.preventDefault();
        over = true;
      }
    }}
    ondragleave={() => (over = false)}
    ondrop={(e) => {
      e.preventDefault();
      over = false;
      const f = [...(e.dataTransfer?.files ?? [])];
      if (f.length) onpick(many ? f : f.slice(0, 1));
    }}
  >
    {#if url}<img src={url} alt="" />{:else if children}<span class="own">
        {@render children()}
      </span>{:else}<Plus size={22} />{/if}
  </button>
  {#if onremove}<button
      type="button"
      class="x"
      disabled={busy}
      aria-label={t('skin.ed.take_out', { name: label })}
      onclick={onremove}
    >
      <X size={16} />
    </button>{/if}
  {#if show}<span class="cap">
      <b class="cut">{label}</b>{#if note}<small class="cut num">{note}</small>{/if}
    </span>{/if}
  <input
    bind:this={el}
    type="file"
    {accept}
    multiple={many}
    hidden
    onchange={(e) => {
      const f = [...(e.currentTarget.files ?? [])];
      e.currentTarget.value = '';
      if (f.length) onpick(f);
    }}
  />
</div>

<style>
  .slot {
    position: relative;
    min-width: 0;
  }
  .slot > button:first-child {
    display: grid;
    place-items: center;
    width: 100%;
    height: 76px;
    padding: 8px;
    border-radius: var(--radius);
    background: var(--fill);
    overflow: hidden;
  }
  .wide > button:first-child {
    height: auto;
    aspect-ratio: 16 / 9;
    padding: 0;
  }
  .slot > button:first-child:hover,
  .over > button:first-child {
    background: var(--fill-3);
  }
  .busy {
    opacity: 0.5;
  }
  img {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
    min-height: 0;
  }
  .wide img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .own {
    opacity: 0.5;
    font-weight: 900;
  }
  .cap {
    display: block;
    padding-top: 6px;
    line-height: 1.35;
  }
  .cap b {
    display: block;
    font-size: var(--t-sm);
    font-weight: 700;
  }
  .cap small {
    display: block;
    font-size: var(--t-xs);
    color: var(--ink-2);
  }
  .x {
    position: absolute;
    right: 4px;
    top: 4px;
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border-radius: 50%;
    background: rgb(0 0 0 / 0.66);
  }
  .x:hover {
    background: #000;
  }
</style>
