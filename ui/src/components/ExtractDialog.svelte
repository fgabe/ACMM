<script lang="ts">
  import { open } from '@tauri-apps/plugin-dialog';
  import Modal from './Modal.svelte';
  import * as act from '../lib/actions';
  import { api, type ExtractReport } from '../lib/api';
  import { store } from '../lib/store.svelte';

  let ids = $state(store.extractPreset.join('\n'));
  let dest = $state<string | null>(null);
  let testMod = $state(false);
  let busy = $state(false);
  let report = $state<ExtractReport | null>(null);

  const list = $derived(ids.split(/[\s,;]+/).filter(Boolean));

  function close() {
    store.extractOpen = false;
    store.extractPreset = [];
  }

  async function pickDest() {
    const d = await open({ title: 'Where to save the extracted files', directory: true });
    if (d) dest = d;
  }

  async function run() {
    busy = true;
    report = (await store.run(() => api.extractAssets(list, dest, testMod))) ?? null;
    busy = false;
    if (report?.test_mod) store.selectedId = report.test_mod;
  }
</script>

<Modal title="Extract game assets" width={560} onclose={close}>
  {#if !report}
    <p class="muted">Get the original files out of your game, exactly as a mod would replace them (decompressed, from the base game, update or DLC).</p>
    <label for="ids" class="eyebrow">Asset ids</label>
    <textarea id="ids" class="field mono" rows="5" placeholder="0x0041f7cb&#10;0x00320929" bind:value={ids}></textarea>
    <div class="row">
      <button class="btn" onclick={pickDest}>Save to folder…</button>
      <span class="mono truncate muted" title={dest ?? ''}>{dest ?? 'No folder chosen'}</span>
    </div>
    <label class="check-row">
      <input type="checkbox" bind:checked={testMod} />
      <span>Also install them unchanged as a <strong>test mod</strong>
        <span class="muted small">— Apply it and the game should look exactly like vanilla. Useful to check the merger with your setup.</span></span>
    </label>
  {:else}
    {#if report.written.length}
      <p><strong>{report.written.length}</strong> file{report.written.length === 1 ? '' : 's'} saved.</p>
      <ul class="files mono">
        {#each report.written.slice(0, 50) as f (f)}<li class="truncate" title={f}>{f.split(/[\\/]/).pop()}</li>{/each}
      </ul>
    {/if}
    {#if report.test_mod}
      <p>Installed and enabled a <strong>Vanilla test</strong> mod. Apply, then check the game in your emulator.</p>
    {/if}
    {#if report.errors.length}
      <div class="notice">
        {#each report.errors as [k, e] (k)}<div><span class="mono">{k}</span>: {e}</div>{/each}
      </div>
    {/if}
  {/if}
  {#snippet footer()}
    {#if !report}
      <button class="btn" onclick={close}>Cancel</button>
      <button class="btn primary" disabled={busy || !list.length || (!dest && !testMod)} onclick={run}>
        {#if busy}<span class="spinner"></span>{/if}Extract {list.length || ''}
      </button>
    {:else}
      {#if dest && report.written.length}<button class="btn" onclick={() => act.openFolder(dest)}>Open folder</button>{/if}
      <button class="btn primary" onclick={close}>Done</button>
    {/if}
  {/snippet}
</Modal>

<style>
  p {
    margin: 0;
    line-height: 1.5;
  }
  textarea {
    width: 100%;
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }
  .check-row {
    display: flex;
    align-items: flex-start;
    gap: var(--space-2);
    cursor: pointer;
    line-height: 1.45;
  }
  .check-row input {
    accent-color: var(--accent);
    margin-top: 3px;
  }
  .small {
    font-size: 12.5px;
  }
  .files {
    list-style: none;
    margin: 0;
    padding: 8px 10px;
    max-height: 180px;
    overflow: auto;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    line-height: 1.8;
  }
  .notice {
    padding: 10px 12px;
    border-radius: var(--radius);
    border: 1px solid var(--warn-line);
    color: var(--warn);
    font-size: 12.5px;
    line-height: 1.5;
    max-height: 160px;
    overflow: auto;
  }
</style>
