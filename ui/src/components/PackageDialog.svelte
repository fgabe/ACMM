<script lang="ts">
  import { open } from '@tauri-apps/plugin-dialog';
  import Modal from './Modal.svelte';
  import Icon from '../lib/Icon.svelte';
  import * as act from '../lib/actions';
  import { api, humanSize, type Issue, type PackageResult } from '../lib/api';
  import { store } from '../lib/store.svelte';

  const mod = $derived(store.mods.find((m) => m.id === store.packageId));
  let issues = $state<Issue[] | null>(null);
  let standalone = $state(true);
  let dest = $state<string | null>(null);
  let busy = $state(false);
  let result = $state<PackageResult | null>(null);

  $effect(() => {
    const id = store.packageId;
    if (id) api.checkOneMod(id).then((i) => (issues = i)).catch(() => (issues = []));
  });

  const serious = $derived(issues?.filter((i) => i.severity !== 'info') ?? []);

  function close() {
    store.packageId = null;
  }

  async function pickDest() {
    const d = await open({ title: 'Where to save the package', directory: true });
    if (d) dest = d;
  }

  async function run() {
    if (!mod || !dest) return;
    busy = true;
    result = (await store.run(() => api.packageMod(mod.id, dest!, standalone))) ?? null;
    busy = false;
  }

  const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;
</script>

{#if mod}
  <Modal title="Package for sharing" width={540} onclose={close}>
    {#if !result}
      <p>Make a clean zip of <strong>{mod.name}</strong>{mod.options.length > 1 ? ` with its ${mod.options.length} variants` : ''}, ready to upload to GameBanana or send to friends.</p>
      <ul class="muted small">
        <li>Assets in the standard mergeable layout, so ACMM and other merge tools can combine it with other mods.</li>
        <li>Its name, version, author, category and description travel along: ACMM fills them in when someone installs it.</li>
        <li>The preview image and a README with install steps.</li>
      </ul>
      {#if issues === null}
        <p class="muted small"><span class="spinner"></span> Checking the mod…</p>
      {:else if serious.length}
        <div class="notice warn">
          <strong>Worth fixing before sharing:</strong>
          {#each serious as i, k (k)}<div>{i.title}. {i.detail}</div>{/each}
        </div>
      {:else}
        <p class="ok small"><Icon name="check" size={14} stroke={2.4} /> No problems found with this mod.</p>
      {/if}
      <label class="check-row">
        <input type="checkbox" bind:checked={standalone} />
        <span>Also make a <strong>ready-to-play</strong> zip <span class="muted small">— merged on its own, for people without ACMM. It can't be combined with other mods that change the same files.</span></span>
      </label>
      <div class="row">
        <button class="btn" onclick={pickDest}><Icon name="folder" size={15} />Save to…</button>
        <span class="mono truncate muted" title={dest ?? ''}>{dest ?? 'No folder chosen'}</span>
      </div>
    {:else}
      <p class="ok"><Icon name="check" size={15} stroke={2.4} /> Packaged ({humanSize(result.report.bytes)}).</p>
      <ul class="files mono">
        <li>{fileName(result.report.zip)}</li>
        {#if result.report.standalone}<li>{fileName(result.report.standalone)}</li>{/if}
      </ul>
    {/if}
    {#snippet footer()}
      {#if !result}
        <button class="btn" onclick={close} disabled={busy}>Cancel</button>
        <button class="btn primary" disabled={busy || !dest} onclick={run}>{#if busy}<span class="spinner"></span>{/if}Package</button>
      {:else}
        <button class="btn" onclick={() => act.openFolder(dest)}>Open folder</button>
        <button class="btn primary" onclick={close}>Done</button>
      {/if}
    {/snippet}
  </Modal>
{/if}

<style>
  p {
    margin: 0;
    line-height: 1.5;
  }
  ul {
    margin: 0;
    padding-left: 18px;
    line-height: 1.6;
  }
  .small {
    font-size: 12.5px;
  }
  .ok {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--ok);
  }
  .notice {
    padding: 10px 12px;
    border-radius: var(--radius);
    font-size: 12.5px;
    line-height: 1.5;
  }
  .notice.warn {
    border: 1px solid var(--warn-line);
    color: var(--warn);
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
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }
  .files {
    list-style: none;
    padding: 8px 10px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
  }
</style>
