<script lang="ts">
  import { Plus, Trash2 } from '@lucide/svelte';
  import { t } from '@/lib/i18n';
  import { toast } from '@/lib/state/toast.svelte';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import IconButton from '@/lib/ui/IconButton.svelte';
  import { fromRows, isTurn, MAX_ICE, problem, toRows, type IceRow } from './ice';
  import Row from './Row.svelte';
  import { store } from './store.svelte';

  const saved = $derived(store.s!.network.ice_servers),
    same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
  let rows = $state<IceRow[]>(toRows(store.s!.network.ice_servers)),
    checked = $state(false),
    busy = $state(false);
  const dirty = $derived(!same(fromRows(rows), fromRows(toRows(saved)))),
    bad = $derived(rows.some(problem));
  async function save() {
    checked = true;
    if (bad || busy) return;
    busy = true;
    const ok = await store.save({ network: { ice_servers: fromRows($state.snapshot(rows)) } });
    busy = false;
    if (ok) {
      rows = toRows(store.s!.network.ice_servers);
      checked = false;
      toast(t('settings.net.ice.saved'));
    }
  }
</script>

<Row id="ice" stack>
  <form
    onsubmit={(e) => {
      e.preventDefault();
      void save();
    }}
  >
    {#each rows as r, i (r)}{const p = $derived(checked ? problem(r) : null)}
      <div class="one">
        <div class="in">
          <Field
            bind:value={r.urls}
            label={t('settings.net.ice.url')}
            placeholder={t('settings.net.ice.url_ph')}
            error={p ? t(`settings.net.ice.${p}`) : null}
            inputmode="url"
            spellcheck="false"
            autocapitalize="off"
            autocomplete="off"
          />
          {#if isTurn(r)}<div class="two">
              <Field
                bind:value={r.username}
                label={t('settings.net.ice.user')}
                spellcheck="false"
                autocapitalize="off"
                autocomplete="off"
              /><Field
                bind:value={r.credential}
                label={t('settings.net.ice.pass')}
                type="password"
                autocomplete="new-password"
              />
            </div>{/if}
        </div>
        <IconButton
          label={r.urls.trim()
            ? t('settings.net.ice.remove', { url: r.urls })
            : t('settings.net.ice.remove_new')}
          onclick={() => rows.splice(i, 1)}
        >
          <Trash2 size={20} />
        </IconButton>
      </div>
    {:else}<p class="dim">{t('settings.net.ice.none')}</p>{/each}
    {#if rows.some(isTurn)}<p class="dim small">{t('settings.net.ice.who')}</p>{/if}
    <div class="act">
      <Button
        disabled={rows.length >= MAX_ICE}
        onclick={() => rows.push({ urls: '', username: '', credential: '' })}
      >
        <Plus size={20} />{t('settings.net.ice.add')}
      </Button>{#if dirty}<Button variant="primary" type="submit" {busy}>
          {t('settings.apply')}
        </Button>{/if}
    </div>
  </form>
</Row>

<style>
  form {
    display: grid;
    gap: 18px;
    max-width: calc(620px * var(--scale));
  }
  .one {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: start;
    gap: 8px;
  }
  .one > :global(button) {
    margin-top: 30px;
  }
  .in {
    display: grid;
    gap: 12px;
  }
  .two {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px;
  }
  .small {
    font-size: var(--t-xs);
  }
  .act {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  @media (max-width: 480px) {
    .two {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
