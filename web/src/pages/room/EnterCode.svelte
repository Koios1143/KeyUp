<script lang="ts">
  import { go } from '@/app/router.svelte';
  import { t } from '@/lib/i18n';
  import Button from '@/lib/ui/Button.svelte';
  import Field from '@/lib/ui/Field.svelte';
  import { readCode } from './invite';
  let code = $state('');
</script>

<form
  onsubmit={(e) => {
    e.preventDefault();
    const c = readCode(code);
    if (c) go(`/r/${c}`);
  }}
>
  <Field
    bind:value={code}
    label={t('room.enter_code')}
    inputmode="numeric"
    autocomplete="off"
    enterkeyhint="go"
  />
  <Button type="submit" disabled={!readCode(code)}>{t('room.enter_go')}</Button>
</form>

<style>
  form {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: end;
    gap: 10px;
    width: 100%;
    max-width: 360px;
    text-align: left;
  }
  form > :global(.b) {
    min-height: 48px;
  }
</style>
