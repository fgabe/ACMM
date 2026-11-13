<script lang="ts">
  import BottomPanel from './components/BottomPanel.svelte';
  import ConflictsDialog from './components/ConflictsDialog.svelte';
  import AboutDialog from './components/AboutDialog.svelte';
  import CheckDialog from './components/CheckDialog.svelte';
  import ExtractDialog from './components/ExtractDialog.svelte';
  import PackageDialog from './components/PackageDialog.svelte';
  import ShareDialog from './components/ShareDialog.svelte';
  import Dialogs from './components/Dialogs.svelte';
  import MenuBar from './components/MenuBar.svelte';
  import Rail from './components/Rail.svelte';
  import StatusBar from './components/StatusBar.svelte';
  import Toasts from './components/Toasts.svelte';
  import WelcomeModal from './components/WelcomeModal.svelte';
  import { CATEGORIES } from './lib/api';
  import { store } from './lib/store.svelte';
  import BrowseView from './views/BrowseView.svelte';
  import ModsView from './views/ModsView.svelte';
  import PerformanceView from './views/PerformanceView.svelte';
  import SettingsView from './views/SettingsView.svelte';

  let ready = $state(false);
  let fatal = $state<string | null>(null);

  $effect(() => {
    store
      .init()
      .then(() => (ready = true))
      .catch((e) => (fatal = String(e)));
  });
</script>

{#if fatal}
  <div class="empty"><h2>Couldn't start</h2><p>{fatal}</p></div>
{:else if !ready}
  <div class="empty"><span class="spinner"></span></div>
{:else}
  <div class="shell">
    <MenuBar />
    <div class="middle">
      <Rail />
      <main>
        {#if store.view === 'mods'}
          <ModsView />
        {:else if store.view === 'settings'}
          <SettingsView />
        {:else if store.view === 'browse'}
          <BrowseView />
        {:else if !store.isRecomp}
          <PerformanceView />
        {:else}
          <ModsView />
        {/if}
        <BottomPanel />
      </main>
    </div>
    <StatusBar />
  </div>
  {#if store.dragOver}
    <div class="drop-overlay" aria-hidden="true"><span>Drop to install</span></div>
  {/if}
  {#if store.installing && !store.install}
    <div class="busy" role="status"><span class="spinner"></span>{store.download ? `Downloading ${store.download.file}… ${Math.round((store.download.received / Math.max(store.download.total, 1)) * 100)}%` : 'Preparing mod…'}</div>
  {/if}
  {#if store.conflictsOpen}<ConflictsDialog />{/if}
  {#if store.extractOpen}<ExtractDialog />{/if}
  {#if store.check}<CheckDialog />{/if}
  {#if store.aboutOpen}<AboutDialog />{/if}
  {#if store.shareMode}<ShareDialog />{/if}
  {#if store.packageId}<PackageDialog />{/if}
  {#if store.snap && store.snap.settings.target_mode === null}<WelcomeModal />{/if}
  <datalist id="cat-list">{#each CATEGORIES as c (c)}<option value={c}></option>{/each}</datalist>
  <Dialogs />
  <Toasts />
{/if}

<style>
  .shell {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  .middle {
    flex: 1;
    display: flex;
    min-height: 0;
  }
  main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .empty {
    height: 100%;
  }
  .drop-overlay {
    position: fixed;
    inset: 0;
    z-index: 50;
    display: flex;
    align-items: center;
    justify-content: center;
    background: var(--overlay);
    pointer-events: none;
  }
  .drop-overlay span {
    padding: var(--space-4) var(--space-5);
    border: 2px dashed var(--accent);
    border-radius: var(--radius-lg);
    background: var(--surface);
    font-family: var(--font-display);
    font-size: 26px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .busy {
    position: fixed;
    left: 50%;
    bottom: 40px;
    transform: translateX(-50%);
    z-index: 55;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: 8px 14px;
    border-radius: var(--radius);
    background: var(--surface);
    border: 1px solid var(--line);
    box-shadow: var(--shadow);
  }
</style>
