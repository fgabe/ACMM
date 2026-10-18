<script lang="ts">
  import { api } from '../lib/api';
  import * as act from '../lib/actions';
  import { store } from '../lib/store.svelte';

  type Item = { label: string; run: () => void; disabled?: boolean; checked?: boolean } | 'sep';
  let openMenu = $state<string | null>(null);

  const snap = $derived(store.snap);

  const menus = $derived<Record<string, Item[]>>({
    File: [
      { label: 'Install mod archive…', run: act.installArchives },
      { label: 'Install mod folder…', run: act.installFolder },
      { label: 'Import mods from a folder…', run: () => act.importFolder() },
      'sep',
      { label: 'Open data folder', run: () => act.openFolder(snap?.app_dir) },
      { label: 'Open merged mod folder', run: () => act.openFolder(snap?.merged_output), disabled: !snap?.output_has_merge },
    ],
    Edit: [
      { label: 'Enable all mods', run: () => act.setAllEnabled(true) },
      { label: 'Disable all mods', run: () => act.setAllEnabled(false) },
      'sep',
      { label: 'Cancel pending changes', run: () => store.run(api.cancelChanges), disabled: !snap?.pending },
      'sep',
      { label: 'New profile…', run: () => act.newProfile(false) },
      { label: 'Duplicate profile…', run: () => act.newProfile(true) },
      { label: 'Rename profile…', run: act.renameProfile },
      { label: 'Delete profile', run: act.deleteProfile, disabled: (snap?.profiles.length ?? 0) < 2 },
      'sep',
      { label: 'Share profile…', run: () => (store.shareMode = 'export'), disabled: !store.mods.length },
      { label: 'Import profile…', run: () => (store.shareMode = 'import') },
    ],
    Tools: [
      { label: 'Apply mods', run: () => store.apply(), disabled: snap?.merging },
      { label: 'Conflicts…', run: () => (store.conflictsOpen = true) },
      { label: 'Check mods…', run: () => store.runCheck() },
      { label: 'Extract game asset…', run: () => (store.extractOpen = true), disabled: !snap?.index.ready },
      { label: 'Package selected mod…', run: () => (store.packageId = store.selectedId), disabled: !store.selectedId },
      { label: 'Remove merged mod from output', run: act.clearOutput, disabled: !snap?.output_has_merge },
      'sep',
      { label: 'Re-index game files', run: () => store.run(api.reindex), disabled: !snap?.settings.romfs },
    ],
    View: [
      { label: 'Dark', checked: snap?.settings.dark_mode, run: () => store.run(() => api.updateSettings({ dark_mode: true })) },
      { label: 'Light', checked: !snap?.settings.dark_mode, run: () => store.run(() => api.updateSettings({ dark_mode: false })) },
      'sep',
      ...(['malice', 'ancient', 'sheikah', 'mono'] as const).map((a) => ({
        label: `Accent: ${a[0].toUpperCase()}${a.slice(1)}`,
        checked: snap?.settings.accent === a,
        run: () => store.run(() => api.updateSettings({ accent: a })),
      })),
      'sep',
      { label: 'Show bottom panel', checked: store.bottomOpen, run: () => (store.bottomOpen = !store.bottomOpen) },
    ],
    Help: [
      { label: 'Project page', run: () => act.openLink('https://github.com/fgabe/acmm') },
      { label: 'Age of Calamity on GameBanana', run: () => act.openLink('https://gamebanana.com/games/8483') },
      'sep',
      { label: 'About ACMM…', run: () => (store.aboutOpen = true) },
    ],
  });

  function pick(item: Item) {
    openMenu = null;
    if (item !== 'sep' && !item.disabled) item.run();
  }

  function onWindowClick(e: MouseEvent) {
    if (!(e.target as HTMLElement).closest('.menubar')) openMenu = null;
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape') openMenu = null;
  }
</script>

<svelte:window onclick={onWindowClick} onkeydown={onKey} />

<div class="menubar">
  <svg width="18" height="18" viewBox="0 0 34 34" aria-hidden="true" class="mark">
    <path d="M17 3 C10 10 6 15 6 21 a11 11 0 0 0 22 0 C28 15 24 10 17 3 Z" fill="none" stroke="currentColor" stroke-width="3" />
    <circle cx="17" cy="21" r="5" fill="currentColor" />
  </svg>
  <span class="title">ACMM</span>
  {#each Object.entries(menus) as [name, items] (name)}
    <div class="menu">
      <button
        class="menu-btn"
        class:open={openMenu === name}
        aria-haspopup="menu"
        aria-expanded={openMenu === name}
        onclick={() => (openMenu = openMenu === name ? null : name)}
        onmouseenter={() => openMenu && (openMenu = name)}>{name}</button
      >
      {#if openMenu === name}
        <div class="dropdown" role="menu">
          {#each items as item, i (i)}
            {#if item === 'sep'}
              <div class="sep" role="separator"></div>
            {:else}
              <button role="menuitem" class="item" disabled={item.disabled} onclick={() => pick(item)}>
                <span class="check">{item.checked ? '✓' : ''}</span>
                {item.label}
              </button>
            {/if}
          {/each}
        </div>
      {/if}
    </div>
  {/each}

  <div class="chips">
    {#if snap?.index.ready}
      <span class="chip"><span class="dot ok"></span>{snap.settings.game_source ? `Game ${snap.settings.game_source.version ?? '?'} · from your game files` : `Game files ready · ${snap.index.assets.toLocaleString()} assets`}</span>
    {:else if snap?.index.loading}
      <span class="chip"><span class="spinner"></span>Reading game files</span>
    {:else}
      <button class="chip warn" onclick={() => (store.view = 'settings')}><span class="dot bad"></span>Game files not set</button>
    {/if}
  </div>
</div>

<style>
  .menubar {
    display: flex;
    align-items: center;
    gap: 2px;
    min-height: 34px;
    padding: 0 var(--space-2) 0 var(--space-3);
    background: var(--rail);
    border-bottom: 1px solid var(--line);
    font-size: 13px;
    position: relative;
    z-index: 20;
  }
  .mark {
    color: var(--accent);
    margin-right: var(--space-2);
  }
  .title {
    font-weight: 700;
    margin-right: var(--space-3);
  }
  .menu {
    position: relative;
  }
  .menu-btn {
    border: 0;
    background: transparent;
    min-height: 28px;
    padding: 0 10px;
    border-radius: var(--radius-sm);
    cursor: pointer;
    transition: background var(--ease);
  }
  .menu-btn:hover,
  .menu-btn.open {
    background: var(--hover);
  }
  .dropdown {
    position: absolute;
    top: calc(100% + 4px);
    left: 0;
    min-width: 240px;
    padding: var(--space-1);
    background: var(--surface);
    border: 1px solid var(--line);
    border-radius: var(--radius);
    box-shadow: var(--shadow);
  }
  .item {
    display: flex;
    align-items: center;
    width: 100%;
    min-height: 32px;
    padding: 0 var(--space-3) 0 var(--space-1);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    text-align: left;
    cursor: pointer;
  }
  .item:hover:not(:disabled) {
    background: var(--accent-soft);
  }
  .item:disabled {
    color: var(--muted);
    cursor: default;
  }
  .check {
    width: 22px;
    text-align: center;
    color: var(--accent);
  }
  .sep {
    height: 1px;
    margin: var(--space-1) 0;
    background: var(--line);
  }
  .chips {
    margin-left: auto;
    display: flex;
    gap: var(--space-2);
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 2px var(--space-2);
    border-radius: var(--radius-sm);
    border: 1px solid var(--line);
    background: transparent;
    font-size: 12px;
    color: var(--muted);
  }
  button.chip {
    cursor: pointer;
    color: var(--warn);
    border-color: var(--warn-line);
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
  }
  .dot.ok {
    background: var(--ok);
  }
  .dot.bad {
    background: var(--warn);
  }
</style>
