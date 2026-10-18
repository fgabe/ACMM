<script lang="ts">
  import Modal from '../components/Modal.svelte';
  import { api, type Conflict } from '../lib/api';
  import { store } from '../lib/store.svelte';

  let rows = $state<Conflict[] | null>(null);

  // Re-query whenever the load order changes.
  $effect(() => {
    void store.snap;
    api.getConflicts().then((r) => (rows = r)).catch(() => (rows = []));
  });

  const isMerged = (r: Conflict) => r.kind === 'rdb' || r.kind === 'patch';
  const real = $derived(rows?.filter((r) => !isMerged(r)) ?? []);
  const merged = $derived(rows?.filter(isMerged) ?? []);
  const kindLabel = { asset: 'Asset', file: 'File', rdb: 'RDB', patch: 'Patch' } as const;
</script>

<Modal title="Conflicts" width={860} onclose={() => (store.conflictsOpen = false)}>
  <p class="muted">When two enabled mods replace the same asset or file, the one higher in the load order wins. RDB files and executable patches shipped by several mods are merged, not overwritten; only patches that change the same bytes clash (see the Log after Apply).</p>
  <div class="body">
    {#if rows === null}
      <div class="empty"><span class="spinner"></span></div>
    {:else if rows.length === 0}
      <div class="empty"><h2>No conflicts</h2><p>None of your enabled mods touch the same files.</p></div>
    {:else}
      <table>
        <thead>
          <tr><th class="c-kind">Type</th><th>Item</th><th>Winner</th><th>Overridden</th></tr>
        </thead>
        <tbody>
          {#each [...real, ...merged] as c, i (i)}
            <tr>
              <td class="c-kind"><span class="tag {c.kind}">{kindLabel[c.kind]}</span></td>
              <td class="mono truncate" title={c.key}>{c.key}</td>
              <td class="truncate">{isMerged(c) ? 'merged' : c.winner}</td>
              <td class="truncate muted">{isMerged(c) ? [c.winner, ...c.losers].join(', ') : c.losers.join(', ')}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  </div>
  {#snippet footer()}
    <button class="btn primary" onclick={() => (store.conflictsOpen = false)}>Close</button>
  {/snippet}
</Modal>

<style>
  p {
    margin: 0;
  }
  .body {
    max-height: min(60vh, 520px);
    overflow: auto;
    border: 1px solid var(--line);
    border-radius: var(--radius);
  }
  table {
    width: 100%;
    border-collapse: collapse;
    table-layout: fixed;
  }
  th {
    position: sticky;
    top: 0;
    padding: 8px var(--space-3);
    background: var(--surface);
    border-bottom: 1px solid var(--line);
    text-align: left;
    font-size: 11.5px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
  }
  td {
    height: 36px;
    padding: 0 var(--space-3);
    border-top: 1px solid var(--line);
  }
  tr:hover td {
    background: var(--hover);
  }
  .c-kind {
    width: 90px;
  }
  .tag {
    padding: 2px 8px;
    border-radius: var(--radius-sm);
    font-size: 12px;
    font-weight: 600;
    border: 1px solid var(--warn-line);
    color: var(--warn);
  }
  .tag.rdb,
  .tag.patch {
    border-color: var(--line);
    color: var(--ok);
  }
</style>
