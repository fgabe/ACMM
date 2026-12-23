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
        title={it.label}
        aria-current={store.view === it.view ? 'page' : undefined}
        onclick={() => (store.view = it.view)}
      >
        <Icon name={it.icon} size={17} />
        <span>{it.label}</span>
      </button>
    {/each}
  </div>

  {#if store.snap?.settings.target_mode}
    <button class="target" onclick={() => (store.view = 'settings')} title="Target: {store.isRecomp ? 'Cataclysm Era' : 'Emulator / Switch'}. Change it in Settings">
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
    padding: var(--space-2) 0;
    background: var(--rail);
  }
  .group {
    display: flex;
    flex-direction: column;
  }
  .item {
    width: 100%;
    height: 40px;
    padding: 0 var(--space-4);
    border: 0;
    background: transparent;
    color: var(--text-soft);
    display: flex;
    align-items: center;
    gap: var(--space-3);
    font-size: 14px;
    font-weight: 500;
    cursor: pointer;
    text-align: left;
    transition: background var(--ease), color var(--ease);
  }
  .item:focus-visible,
  .target:focus-visible {
    outline-offset: -2px;
  }
  .item:hover {
    background: var(--hover);
    color: var(--text);
  }
  .item.current {
    background: var(--bg);
    color: var(--accent);
    font-weight: 600;
  }
  .target {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-height: 44px;
    padding: var(--space-1) 21px;
    border: 0;
    background: transparent;
    color: var(--text);
    cursor: pointer;
    text-align: left;
    transition: background var(--ease);
  }
  .target:hover {
    background: var(--hover);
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
    font-size: 12px;
    color: var(--muted);
    line-height: 1.1;
  }
  .target-name {
    font-size: 12.5px;
    font-weight: 600;
    line-height: 1.3;
  }
  /* Small windows: icons only, so the content gets the room. */
  @media (max-width: 1050px) {
    nav {
      flex-basis: 50px;
    }
    .item span,
    .target-text {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip: rect(0 0 0 0);
    }
  }
</style>
