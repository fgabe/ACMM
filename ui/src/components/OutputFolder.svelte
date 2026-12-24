<script lang="ts">
  import { open } from '@tauri-apps/plugin-dialog';
  import { api, type Emulator } from '../lib/api';
  import * as act from '../lib/actions';
  import Icon from '../lib/Icon.svelte';
  import { store } from '../lib/store.svelte';

  const TITLE_ID = '01002B00111A2000';
  let emulators = $state<Emulator[]>([]);
  let mergedName = $state('');

  const snap = $derived(store.snap);
  const s = $derived(snap?.settings);

  $effect(() => {
    api.detectEmulators().then((e) => (emulators = e));
  });
  // A string, so other changes don't reset what's being typed.
  const savedName = $derived(s?.merged_name ?? '');
  $effect(() => {
    mergedName = savedName;
  });

  async function pickOutput() {
    const dir = await open({ title: 'Choose the output folder', directory: true });
    if (dir) await store.run(() => api.updateSettings({ output_dir: dir, output_subfolder: true }));
  }

  async function pickSd() {
    const sd = await open({ title: 'Choose the root of your SD card', directory: true });
    if (sd) {
      const sep = sd.includes('\\') ? '\\' : '/';
      await store.run(() => api.updateSettings({ output_dir: [sd.replace(/[\\/]$/, ''), 'atmosphere', 'contents', TITLE_ID].join(sep), output_subfolder: false }));
    }
  }

  function saveName() {
    if (s && mergedName.trim() && mergedName !== s.merged_name) store.run(() => api.updateSettings({ merged_name: mergedName }));
  }
</script>

<div class="stack">
  {#if store.isRecomp}
    <p class="muted">Merged mods go into Cataclysm Era's <span class="mono">mods/</span> folder and are synced with <span class="mono">cataclysmera.ini</span> on Apply.</p>
    <div class="row wrap-row">
      <button class="btn" onclick={pickOutput}><Icon name="folder" size={15} />Custom folder…</button>
    </div>
  {:else}
    <p class="muted">Where the merged mod is written. Pick your emulator, a custom folder, or a Switch SD card.</p>
    <div class="row wrap-row">
      {#each emulators as e (e.path)}
        <button
          class="btn"
          class:selected={s?.output_dir === e.path}
          title={e.path}
          onclick={() => store.run(() => api.updateSettings({ output_dir: e.path, output_subfolder: e.subfolder }))}>{e.name}</button
        >
      {/each}
      <button class="btn" onclick={pickOutput}><Icon name="folder" size={15} />Custom folder…</button>
      <button class="btn" onclick={pickSd}>Switch SD card…</button>
    </div>
  {/if}
  <div class="row">
    <label class="switch-label">
      <input type="checkbox" checked={s?.output_subfolder} onchange={(e) => store.run(() => api.updateSettings({ output_subfolder: e.currentTarget.checked }))} />
      Put it in its own folder named
    </label>
    <input class="field" style="width: 240px" bind:value={mergedName} disabled={!s?.output_subfolder} onblur={saveName} onkeydown={(e) => e.key === 'Enter' && saveName()} aria-label="Merged mod folder name" />
  </div>
  <p class="muted small">Emulators need their own folder per mod; Atmosphere on a real Switch does not. On an SD card, executable patches go to <span class="mono">atmosphere/exefs_patches/ACMM/</span> as IPS files.</p>
  <div class="row">
    <span class="muted nowrap">Merged mod goes to</span>
    <span class="path mono truncate" class:unset={!snap?.merged_output} title={snap?.merged_output ?? ''}>{snap?.merged_output ?? 'Not set'}</span>
    {#if snap?.output_has_merge}
      <button class="btn" onclick={() => act.openFolder(snap?.merged_output)}>Open</button>
      <button class="btn danger" onclick={act.clearOutput}>Remove merged mod</button>
    {/if}
  </div>
</div>

<style>
  .stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  p {
    margin: 0;
    line-height: 1.5;
  }
  .small {
    font-size: 12.5px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }
  .wrap-row {
    flex-wrap: wrap;
  }
  .path {
    padding: 6px 10px;
    border-radius: var(--radius);
    background: var(--field);
    border: 1px solid var(--line);
    flex: 0 1 auto;
  }
  .path.unset {
    color: var(--warn);
  }
  .nowrap {
    white-space: nowrap;
  }
  .btn.selected {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .switch-label {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    cursor: pointer;
  }
  .switch-label input {
    accent-color: var(--accent);
    width: 16px;
    height: 16px;
  }
</style>
