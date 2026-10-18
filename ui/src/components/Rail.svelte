<script lang="ts">
  import Icon, { type IconName } from '../lib/Icon.svelte';
  import { store, type View } from '../lib/store.svelte';

  const items: { view: View; label: string; icon: IconName }[] = [
    { view: 'mods', label: 'Mods', icon: 'mods' },
    { view: 'browse', label: 'Browse GameBanana', icon: 'browse' },
    { view: 'performance', label: 'Performance', icon: 'performance' },
    { view: 'conflicts', label: 'Conflicts', icon: 'conflicts' },
    { view: 'settings', label: 'Settings', icon: 'settings' },
  ];
  const conflictCount = $derived(store.mods.filter((m) => m.enabled && m.loses > 0).length);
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
      {#if it.view === 'conflicts' && conflictCount > 0}
        <span class="badge">{conflictCount}</span>
      {/if}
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
    position: relative;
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
  .badge {
    position: absolute;
    top: 6px;
    right: 5px;
    min-width: 16px;
    height: 16px;
    padding: 0 4px;
    border-radius: 8px;
    background: var(--warn);
    color: #1a1200;
    font-size: 10.5px;
    font-weight: 700;
    line-height: 16px;
  }
</style>
