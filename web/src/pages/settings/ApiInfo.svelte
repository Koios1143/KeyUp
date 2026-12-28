<script lang="ts">
  import { ExternalLink } from '@lucide/svelte';
  import { BASE } from '@/lib/api';
  import { t } from '@/lib/i18n';
  import { session } from '@/lib/state/session.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import { copy } from './copy';
  import Row from './Row.svelte';
  import { store } from './store.svelte';
  import Switch from './Switch.svelte';
  import Tokens from './Tokens.svelte';
  const on = $derived(
      session.isOwner && store.s
        ? store.s.features.public_api
        : !!session.info?.features.public_api,
    ),
    root = location.origin + BASE;
  const sample = `curl "${root}/songs?limit=5" \\\n  -H "Authorization: Bearer ${t('settings.api.yours')}"`;
</script>

{#if session.isOwner}<Switch
    id="f_public_api"
    checked={on}
    onchange={(v) => store.save({ features: { public_api: v } })}
  />{/if}
<Tokens {on} />
<Row id="token" stack>
  <ol>
    <li>{t('settings.api.step_1')}</li>
    <li>{t('settings.api.step_2')}</li>
    <li>{t('settings.api.step_3')}</li>
  </ol>
  <div class="code">
    <pre>{sample}</pre>
    <Button onclick={() => copy(sample)}>{t('settings.copy')}</Button>
  </div>
</Row>
<Row id="docs">
  <a class="ext" href="{BASE}/docs" target="_blank" rel="noreferrer">
    {t('settings.api.docs')}<ExternalLink size={18} />
  </a><a class="ext" href="{BASE}/openapi.json" target="_blank" rel="noreferrer">
    {t('settings.api.schema')}<ExternalLink size={18} />
  </a>
</Row>

<style>
  .ext {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-height: var(--ctl);
    padding: 0 18px;
    border-radius: 99px;
    background: var(--fill-2);
    font-weight: 700;
  }
  .ext:hover {
    background: var(--fill-3);
  }
  ol {
    list-style: decimal;
    padding-left: 1.4em;
    display: grid;
    gap: 4px;
  }
  .code {
    margin-top: 16px;
    display: grid;
    gap: 10px;
    justify-items: start;
  }
  pre {
    margin: 0;
    width: 100%;
    overflow-x: auto;
    padding: 16px;
    border-radius: 12px;
    background: var(--fill);
    font:
      500 var(--t-xs)/1.6 Consolas,
      ui-monospace,
      monospace;
  }
</style>
