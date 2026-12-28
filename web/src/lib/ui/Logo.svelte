<!--
  KeyUp logo. The geometry comes from design/logo/mark.py; change the shape there. With word, the
  mark serves as the K, followed by eyUp.
-->
<script lang="ts">
  type Props = { /** Mark height (px) */ size?: number; word?: boolean };
  const { size = 32, word = false }: Props = $props();
</script>

<span class="logo" style:font-size="calc({size}px * var(--scale, 1))" role="img" aria-label="KeyUp">
  <svg viewBox="16 11 67.01 74" aria-hidden="true">
    <path
      fill="currentColor"
      d="M16 34.6A3.6 3.6 0 0 1 19.6 31L30.8 31A3.6 3.6 0 0 1 34.4 34.6L34.4 81.4A3.6 3.6 0 0 1 30.8 85L19.6 85A3.6 3.6 0 0 1 16 81.4ZM53.58 73.38A3.6 3.6 0 0 1 54.06 68.88L62.16 60.78A3.6 3.6 0 0 1 67.73 61.37L80.78 81.56A2.23 2.23 0 0 1 78.91 85L63.06 85A3.6 3.6 0 0 1 60.03 83.36ZM40 50.49A3.6 3.6 0 0 1 41.05 47.95L74.19 14.81A2.23 2.23 0 0 1 78 16.39L78 35.53A3.6 3.6 0 0 1 76.95 38.08L43.81 71.21A2.23 2.23 0 0 1 40 69.63Z"
    />
  </svg>{#if word}<span aria-hidden="true">eyUp</span>{/if}
</span>

<style>
  .logo {
    display: inline-flex;
    align-items: flex-end;
    line-height: 1;
    white-space: nowrap;
  }
  svg {
    height: 1em;
    width: 0.9055em;
    flex: none;
  }
  .logo > span {
    font-size: 0.97em;
    line-height: 1;
    height: 1em;
    font-weight: 750;
    letter-spacing: -0.035em;
    margin: 0 0 -0.046em 0.03em;
  }
</style>
