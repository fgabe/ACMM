<script lang="ts">
  import { api } from '../lib/api';
  import * as act from '../lib/actions';
  import icon from '../assets/icon.png';
  import { store, type View } from '../lib/store.svelte';

  type Item = { label: string; run: () => void; disabled?: boolean; checked?: boolean } | 'sep';
  let openMenu = $state<string | null>(null);

  const snap = $derived(store.snap);
  const views = $derived<[View, string][]>([
    ['mods', 'Mods'],
    ['browse', 'GameBanana'],
    ...(store.isRecomp ? [] : ([['performance', 'Performance']] as [View, string][])),
    ['settings', 'Settings'],
  ]);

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
      { label: 'Mods as a showcase', checked: store.layout.modList === 'showcase', run: () => (store.layout.modList = 'showcase') },
      { label: 'Mods as a list', checked: store.layout.modList === 'list', run: () => (store.layout.modList = 'list') },
      'sep',
      { label: 'Show bottom panel', checked: store.bottomOpen, run: () => (store.bottomOpen = !store.bottomOpen) },
    ],
    Help: [
      { label: 'Project page', run: () => act.openLink('https://github.com/fgabe/acmm') },
      { label: 'Age of Calamity on GameBanana', run: () => act.openLink('https://gamebanana.com/games/8483') },
      { label: 'Copy report for a bug…', run: act.showReport },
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

<header class="menubar" class:over-art={store.showcase}>
  <img src={icon} width="38" height="38" alt="ACMM" class="mark" />
  <nav aria-label="Main">
    {#each views as [view, label] (view)}
      <button class="view" class:current={store.view === view} aria-current={store.view === view ? 'page' : undefined} onclick={() => (store.view = view)}>{label}</button>
    {/each}
  </nav>
  <div class="menus">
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
  </div>

  <div class="chips">
    {#if snap?.index.ready}
      <span class="chip" title="{snap.index.assets.toLocaleString()} assets"><span class="dot ok"></span>{snap.settings.game_source?.version ? `Game ${snap.settings.game_source.version}` : 'Game files ready'}</span>
    {:else if snap?.index.loading}
      <span class="chip"><span class="spinner"></span>Reading game files</span>
    {:else}
      <button class="chip warn" onclick={() => (store.view = 'settings')}><span class="dot bad"></span>Game files not set</button>
    {/if}
  </div>
</header>

<style>
  .menubar {
    display: flex;
    align-items: center;
    flex: 0 0 56px;
    padding: 0 var(--space-4);
    background: var(--rail);
    border-bottom: 1px solid var(--line);
    font-size: 13px;
    position: relative;
    z-index: 20;
  }
  /* The picture runs up behind the bar; the scrim keeps the labels readable on any image. */
  .menubar.over-art {
    background: transparent;
    border-bottom-color: transparent;
  }
  .menubar.over-art::before {
    content: '';
    position: absolute;
    inset: 0 0 -36px;
    z-index: -1;
    pointer-events: none;
    background: linear-gradient(color-mix(in srgb, var(--bg) 92%, transparent), color-mix(in srgb, var(--bg) 80%, transparent) 45%, transparent);
  }
  nav,
  .menus {
    display: flex;
    align-self: stretch;
  }
  .menus {
    align-items: center;
    margin-left: auto;
  }
  .view {
    padding: 0 14px;
    border: 0;
    background: transparent;
    color: var(--text-soft);
    font-size: 15px;
    font-weight: 600;
    cursor: pointer;
    transition: color var(--ease), box-shadow var(--ease);
  }
  .view:hover {
    color: var(--text);
    box-shadow: inset 0 -3px var(--line);
  }
  .view.current {
    color: var(--text);
    box-shadow: inset 0 -3px var(--accent);
  }
  .view:focus-visible {
    outline-offset: -3px;
  }
  .mark {
    margin-right: var(--space-2);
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
    right: 0;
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
    margin-left: var(--space-3);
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
    color: var(--text-soft);
    white-space: nowrap;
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
