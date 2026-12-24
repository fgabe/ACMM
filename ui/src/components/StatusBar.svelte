<script lang="ts">
  import { openLink } from '../lib/actions';
  import { store } from '../lib/store.svelte';

  const enabled = $derived(store.mods.filter((m) => m.enabled).length);
  const newer = $derived(store.snap?.new_version);
  const updates = $derived(store.mods.filter((m) => m.update).length);
</script>

<footer>
  <button class="link" aria-expanded={store.bottomOpen} onclick={() => (store.bottomOpen = !store.bottomOpen)}>Log</button>
  {#if store.progress}
    <span class="progress" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(store.progress.fraction * 100)}>
      <span class="bar" style:width="{Math.round(store.progress.fraction * 100)}%"></span>
    </span>
    <span class="truncate">{store.progress.message}</span>
  {:else}
    <span class="count">{enabled} of {store.mods.length} mods enabled</span>
    <span class="truncate">Output: {store.snap?.merged_output ?? 'not set'}</span>
  {/if}
  {#if updates}
    <button class="upd" onclick={() => (store.view = 'browse')}>GameBanana: {updates} update{updates === 1 ? '' : 's'}</button>
  {/if}
  {#if newer}
    <button class="upd" title="Open the download page" onclick={() => openLink(newer.url)}>ACMM {newer.version} is out</button>
  {/if}
  <span class="right">
    {#if store.view === 'mods'}<!-- The Mods view shows this next to Apply. -->{:else if store.snap?.merging}Applying…{:else if store.snap?.pending}{store.snap.pending} pending change{store.snap.pending === 1 ? '' : 's'}{:else if store.snap?.output_stale}Output not applied{:else if store.snap?.output_has_merge}Up to date{/if}
  </span>
  {#if store.snap?.settings.target_mode}
    <button class="link" title="What you're modding for. Change it in Settings" onclick={() => (store.view = 'settings')}>{store.isRecomp ? 'Cataclysm Era' : 'Emulator / Switch'}</button>
  {/if}
</footer>

<style>
  footer {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    min-height: 26px;
    padding: 0 var(--space-3);
    background: var(--rail);
    border-top: 1px solid var(--line);
    color: var(--text-soft);
    font-size: 12px;
    font-weight: 500;
  }
  .right {
    margin-left: auto;
    white-space: nowrap;
    color: var(--muted);
  }
  .count {
    white-space: nowrap;
  }
  .link {
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    padding: 2px 6px;
    margin: 0 -6px;
    font: inherit;
    font-weight: 600;
    white-space: nowrap;
    cursor: pointer;
  }
  .link:hover,
  .link[aria-expanded='true'] {
    color: var(--text);
    background: var(--field);
  }
  .upd {
    border: 0;
    background: transparent;
    color: var(--accent);
    font: inherit;
    font-weight: 600;
    text-decoration: underline;
    cursor: pointer;
    padding: 0;
    white-space: nowrap;
  }
  .progress {
    position: relative;
    width: 180px;
    height: 6px;
    border-radius: 3px;
    background: var(--field);
    overflow: hidden;
    flex-shrink: 0;
  }
  .bar {
    position: absolute;
    inset: 0 auto 0 0;
    background: var(--accent);
    transition: width var(--ease);
  }
</style>
