<script lang="ts">
  import type { Profile } from '@/lib/api/types';
  let { profile, size = 40 }: { profile: Profile | null | undefined; size?: number } = $props();
</script>

{#if profile?.avatar}<img
    src={profile.avatar}
    alt=""
    style:width="{size}px"
    style:height="{size}px"
  />
{:else}<span
    aria-hidden="true"
    style:width="{size}px"
    style:height="{size}px"
    style:font-size="{size * 0.42}px"
    style:background={profile?.card.color ?? 'var(--fill-3)'}
  >
    {[...(profile?.name ?? '?')][0]}
  </span>{/if}

<style>
  img,
  span {
    border-radius: 50%;
    object-fit: cover;
    flex: none;
  }
  span {
    display: grid;
    place-items: center;
    font-weight: 900;
    color: #0b0b0d;
  }
</style>
