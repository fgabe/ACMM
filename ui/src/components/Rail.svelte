<script lang="ts">
  import Icon, { type IconName } from '../lib/Icon.svelte';
  import { store, type View } from '../lib/store.svelte';

  const items = $derived<{ view: View; label: string; icon: IconName }[]>(
    store.isRecomp
      ? [
          { view: 'mods', label: 'Mods', icon: 'mods' },
          { view: 'browse', label: 'GameBanana', icon: 'browse' },
          { view: 'settings', label: 'Settings', icon: 'settings' },
        ]
      : [
          { view: 'mods', label: 'Mods', icon: 'mods' },
          { view: 'browse', label: 'GameBanana', icon: 'browse' },
          { view: 'performance', label: 'Performance', icon: 'performance' },
          { view: 'settings', label: 'Settings', icon: 'settings' },
        ],
  );
</script>

<nav aria-label="Main">
  <div class="group">
    {#each items as it (it.view)}
      <button
        class="item"
        class:current={store.view === it.view}
        aria-current={store.view === it.view ? 'page' : undefined}
        onclick={() => (store.view = it.view)}
      >
        <Icon name={it.icon} size={17} />
        <span>{it.label}</span>
      </button>
    {/each}
  </div>

  {#if store.snap?.settings.target_mode}
    <button class="target" onclick={() => (store.view = 'settings')} title="Change target in Settings">
      <span class="dot" class:recomp={store.isRecomp}></span>
      <span class="target-text">
        <span class="target-label">Target</span>
        <span class="target-name truncate">{store.isRecomp ? 'Cataclysm Era' : 'Emulator / Switch'}</span>
      </span>
    </button>
  {/if}
</nav>

<style>
  nav {
    flex: 0 0 176px;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    padding: var(--space-3) var(--space-2);
    background: var(--rail);
    border-right: 1px solid var(--line);
  }
  .group {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .item {
    width: 100%;
    height: 34px;
    padding: 0 10px;
    border: 1px solid transparent;
    border-radius: var(--radius);
    background: transparent;
    color: var(--text-soft);
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 13.5px;
    font-weight: 500;
    cursor: pointer;
    text-align: left;
    transition: background var(--ease), color var(--ease), border-color var(--ease);
  }
  .item:hover {
    background: var(--hover);
    color: var(--text);
  }
  .item.current {
    background: var(--surface);
    border-color: var(--line);
    color: var(--text);
    font-weight: 600;
  }
  .item.current :global(svg) {
    color: var(--accent);
  }
  .target {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 8px 10px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--text);
    cursor: pointer;
    text-align: left;
    transition: background var(--ease), border-color var(--ease);
  }
  .target:hover {
    background: var(--field-hover);
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--muted);
    flex-shrink: 0;
  }
  .dot.recomp {
    background: var(--ok);
  }
  .target-text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .target-label {
    font-size: 10.5px;
    color: var(--muted);
    line-height: 1.1;
  }
  .target-name {
    font-size: 12.5px;
    font-weight: 600;
    line-height: 1.3;
  }
</style>
