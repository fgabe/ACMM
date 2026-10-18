<script lang="ts">
  // The toolbar's apply state: pending changes with Cancel / Apply, Applying…, or Up to date.
  import Icon from '../lib/Icon.svelte';
  import { api } from '../lib/api';
  import { store } from '../lib/store.svelte';

  const snap = $derived(store.snap);
</script>

{#if snap?.merging}
  <span class="state"><span class="spinner"></span>Applying…</span>
{:else if snap?.pending}
  <div class="pending">
    <span>{snap.pending} pending change{snap.pending === 1 ? '' : 's'}</span>
    <button class="btn" onclick={() => store.run(api.cancelChanges)}>Cancel</button>
    <button class="btn primary caps" onclick={() => store.apply()}><Icon name="play" size={13} />Apply</button>
  </div>
{:else if snap?.output_has_merge}
  <span class="state ok"><Icon name="check" size={15} stroke={2.4} />Up to date</span>
{/if}

<style>
  .pending {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: 3px 3px 3px var(--space-3);
    border-radius: var(--radius);
    background: var(--warn-soft);
    border: 1px solid var(--warn-line);
    font-weight: 600;
    color: var(--warn);
  }
  .pending .btn {
    min-height: 28px;
  }
  .state {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
    color: var(--muted);
  }
  .state.ok {
    color: var(--ok);
  }
</style>
