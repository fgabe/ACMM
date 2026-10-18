<script lang="ts">
  import Icon, { type IconName } from '../lib/Icon.svelte';
  import { store, type View } from '../lib/store.svelte';

  const items: { view: View; label: string; icon: IconName }[] = [
    { view: 'mods', label: 'Mods', icon: 'mods' },
    { view: 'browse', label: 'Browse GameBanana', icon: 'browse' },
    { view: 'performance', label: 'Performance', icon: 'performance' },
    { view: 'settings', label: 'Settings', icon: 'settings' },
  ];
</script>

<nav aria-label="Main">
  {#each items as it (it.view)}
    <button
      class:current={store.view === it.view}
      aria-current={store.view === it.view ? 'page' : undefined}
      aria-label={it.label}
      title={it.label}
      onclick={() => (store.view = it.view)}
    >
      <Icon name={it.icon} size={20} />
    </button>
  {/each}
</nav>

<style>
  nav {
    flex: 0 0 56px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-1);
    padding: 10px 0;
    background: var(--rail);
    border-right: 1px solid var(--line);
  }
  button {
    width: 44px;
    height: 44px;
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    color: var(--muted);
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background var(--ease), color var(--ease);
  }
  button:hover {
    background: var(--hover);
    color: var(--text);
  }
  button.current {
    background: var(--hover);
    color: var(--accent);
    box-shadow: inset 3px 0 0 var(--accent);
  }
</style>
