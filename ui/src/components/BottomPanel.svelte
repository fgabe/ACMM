<script lang="ts">
  import * as act from '../lib/actions';
  import Icon from '../lib/Icon.svelte';
  import { LAYOUT_DEFAULTS, store } from '../lib/store.svelte';
  import Resizer from './Resizer.svelte';

  let logEl: HTMLDivElement | undefined = $state();
  const snap = $derived(store.snap);

  // Keep the log scrolled to the newest line.
  $effect(() => {
    void store.log.length;
    if (logEl) logEl.scrollTop = logEl.scrollHeight;
  });
</script>

{#if store.bottomOpen}
  <Resizer bind:size={store.layout.bottom} axis="y" reverse min={80} max={() => window.innerHeight * 0.6} initial={LAYOUT_DEFAULTS.bottom} label="Resize the bottom panel" />
{/if}
<section class="bottom" class:collapsed={!store.bottomOpen} aria-label="Bottom panel" style:height={store.bottomOpen ? `${store.layout.bottom}px` : null}>
  <div class="tabs">
    <div class="tablist" role="tablist">
    {#each [['log', 'Log'], ['install', 'Install'], ['deploy', 'Deploy']] as [id, label] (id)}
      <button
        role="tab"
        aria-selected={store.bottomTab === id && store.bottomOpen}
        class:active={store.bottomTab === id && store.bottomOpen}
        onclick={() => {
          store.bottomOpen = !(store.bottomOpen && store.bottomTab === id);
          store.bottomTab = id as typeof store.bottomTab;
        }}>{label}</button
      >
    {/each}
    </div>
    <span class="last truncate">
      {#if !store.bottomOpen && store.log.length}{store.log[store.log.length - 1].text}{/if}
    </span>
    <button class="toggle" aria-label={store.bottomOpen ? 'Collapse panel' : 'Expand panel'} onclick={() => (store.bottomOpen = !store.bottomOpen)}>
      <span class:flip={!store.bottomOpen}><Icon name="chevron" size={16} /></span>
    </button>
  </div>

  {#if store.bottomOpen}
    {#if store.bottomTab === 'log'}
      <div class="log mono" bind:this={logEl}>
        {#each store.log as l, i (i)}
          <div class={l.level}>{l.text}</div>
        {:else}
          <div class="muted">Nothing logged yet.</div>
        {/each}
      </div>
    {:else if store.bottomTab === 'install'}
      <div class="install">
        <div class="drop" class:active={store.dragOver}>
          <Icon name="download" size={22} />
          <span>Drop .zip, .7z or mod folders anywhere on this window</span>
        </div>
        <div class="btns">
          <button class="btn" onclick={act.installArchives}><Icon name="archive" size={15} />Archive…</button>
          <button class="btn" onclick={act.installFolder}><Icon name="folder" size={15} />Folder…</button>
          <button class="btn" onclick={() => act.importFolder()}>Import folder of mods…</button>
        </div>
      </div>
    {:else}
      <div class="deploy">
        <div class="kv"><span class="muted">Output</span><span class="mono truncate">{snap?.merged_output ?? 'not set'}</span></div>
        <div class="btns">
          <button class="btn primary caps" disabled={snap?.merging} onclick={() => store.apply()}><Icon name="play" size={13} />Apply</button>
          <button class="btn" disabled={!snap?.output_has_merge} onclick={() => act.openFolder(snap?.merged_output)}>Open</button>
          <button class="btn danger" disabled={!snap?.output_has_merge} onclick={act.clearOutput}>Remove merged mod</button>
          <button class="btn ghost" onclick={() => (store.view = 'settings')}>Change…</button>
        </div>
      </div>
    {/if}
  {/if}
</section>

<style>
  .bottom {
    border-top: 1px solid var(--line);
    background: var(--console);
    display: flex;
    flex-direction: column;
    height: 150px;
    flex-shrink: 0;
  }
  .bottom.collapsed {
    height: auto;
  }
  .tabs {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 0 var(--space-2);
    border-bottom: 1px solid var(--line);
    min-height: 32px;
  }
  .tablist {
    display: flex;
    gap: 2px;
  }
  .tabs button[role='tab'] {
    min-height: 32px;
    padding: 0 12px;
    border: 0;
    background: transparent;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--muted);
    cursor: pointer;
    transition: color var(--ease);
  }
  .tabs button[role='tab']:hover,
  .tabs button.active {
    color: var(--text);
  }
  .tabs button.active {
    box-shadow: inset 0 -2px 0 var(--accent);
  }
  .last {
    flex: 1;
    padding: 0 var(--space-3);
    font-size: 12px;
    color: var(--muted);
  }
  .toggle {
    border: 0;
    background: transparent;
    color: var(--muted);
    cursor: pointer;
    padding: 4px;
    border-radius: var(--radius-sm);
    display: flex;
  }
  .toggle:hover {
    color: var(--text);
    background: var(--hover);
  }
  .flip {
    display: flex;
    transform: rotate(180deg);
  }
  .log {
    flex: 1;
    overflow: auto;
    padding: 6px 14px 8px;
    line-height: 1.7;
    user-select: text;
    color: var(--text-soft);
  }
  .log .warn {
    color: var(--warn);
  }
  .log .error {
    color: var(--danger);
  }
  .log .success {
    color: var(--ok);
  }
  .install,
  .deploy {
    flex: 1;
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-3) var(--space-4);
    flex-wrap: wrap;
  }
  .drop {
    flex: 1;
    min-width: 260px;
    align-self: stretch;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-3);
    border: 1.5px dashed var(--line);
    border-radius: var(--radius);
    color: var(--muted);
    transition: border-color var(--ease), color var(--ease);
  }
  .drop.active {
    border-color: var(--accent);
    color: var(--text);
  }
  .btns {
    display: flex;
    gap: var(--space-2);
    flex-wrap: wrap;
  }
  .kv {
    display: flex;
    gap: var(--space-3);
    min-width: 0;
    flex: 1;
  }
</style>
