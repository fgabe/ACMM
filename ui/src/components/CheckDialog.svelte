<script lang="ts">
  import Modal from './Modal.svelte';
  import Icon from '../lib/Icon.svelte';
  import type { Issue } from '../lib/api';
  import { store } from '../lib/store.svelte';

  const issues = $derived(store.check?.issues ?? []);
  const forApply = $derived(store.check?.forApply ?? false);
  const blocking = $derived(issues.some((i) => i.severity === 'error' && !i.mod_id));
  const groups = $derived.by(() => {
    const g = new Map<string, Issue[]>();
    for (const i of issues) {
      const k = i.mod_name ?? 'Setup';
      g.set(k, [...(g.get(k) ?? []), i]);
    }
    return [...g.entries()];
  });

  function close() {
    store.check = null;
  }

  function applyAnyway() {
    store.check = null;
    store.apply(true);
  }

  function select(id: string | null) {
    if (!id) return;
    store.check = null;
    store.view = 'mods';
    store.selectedId = id;
  }
</script>

<Modal title={forApply ? 'Before applying' : 'Mod check'} width={620} onclose={close}>
  {#if issues.length === 0}
    <p class="ok"><Icon name="check" size={16} stroke={2.4} />Nothing to report. Your enabled mods look fine.</p>
  {:else}
    {#if forApply}<p class="muted">Some mods may not work as expected. You can fix them first or apply anyway.</p>{/if}
    <div class="list">
      {#each groups as [name, list] (name)}
        <div class="group">
          {#if list[0].mod_id}
            <button class="mod-name" onclick={() => select(list[0].mod_id)} title="Show this mod">{name}</button>
          {:else}
            <div class="mod-name">{name}</div>
          {/if}
          {#each list as i, n (n)}
            <div class="issue {i.severity}">
              <span class="ico"><Icon name={i.severity === 'info' ? 'check' : 'warn'} size={15} /></span>
              <div>
                <div class="title">{i.title}</div>
                <div class="detail">{i.detail}</div>
              </div>
            </div>
          {/each}
        </div>
      {/each}
    </div>
  {/if}
  {#snippet footer()}
    {#if forApply}
      <button class="btn" onclick={close}>Cancel</button>
      <button class="btn primary caps" disabled={blocking} onclick={applyAnyway}><Icon name="play" size={13} />Apply anyway</button>
    {:else}
      <button class="btn primary" onclick={close}>Close</button>
    {/if}
  {/snippet}
</Modal>

<style>
  p {
    margin: 0;
    line-height: 1.5;
  }
  .ok {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    color: var(--ok);
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    max-height: min(60vh, 520px);
    overflow: auto;
  }
  .group {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  .mod-name {
    align-self: flex-start;
    padding: 0;
    border: 0;
    background: transparent;
    font-weight: 700;
    text-align: left;
  }
  button.mod-name {
    cursor: pointer;
    text-decoration: underline dotted;
    text-underline-offset: 3px;
  }
  .issue {
    display: flex;
    gap: 10px;
    padding: 8px 10px;
    border-radius: var(--radius);
    border: 1px solid var(--line);
  }
  .issue.error {
    border-color: var(--danger-line);
  }
  .issue.warning {
    border-color: var(--warn-line);
  }
  .ico {
    display: flex;
    padding-top: 1px;
    color: var(--muted);
  }
  .error .ico {
    color: var(--danger);
  }
  .warning .ico {
    color: var(--warn);
  }
  .title {
    font-weight: 600;
  }
  .detail {
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--text-soft);
    white-space: pre-line;
    user-select: text;
  }
</style>
