<script lang="ts">
  import { open } from '@tauri-apps/plugin-dialog';
  import { api, type Emulator } from '../lib/api';
  import * as act from '../lib/actions';
  import Icon from '../lib/Icon.svelte';
  import { store } from '../lib/store.svelte';

  const TITLE_ID = '01002B00111A2000';
  let emulators = $state<Emulator[]>([]);
  let dumps = $state<string[]>([]);
  let mergedName = $state('');

  const snap = $derived(store.snap);
  const s = $derived(snap?.settings);

  $effect(() => {
    api.detectEmulators().then((e) => (emulators = e));
    api.detectDumps().then((d) => (dumps = d));
  });
  $effect(() => {
    if (s) mergedName = s.merged_name;
  });

  async function pickRomfs(path?: string) {
    const dir = path ?? (await open({ title: 'Choose the game romfs folder', directory: true }));
    if (dir) await store.run(() => api.setRomfs(dir), 'Game files set');
  }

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

<div class="scroll">
  <div class="wrap">
    <h1>Settings</h1>

    {#if !s?.romfs}
      <div class="welcome">
        <strong>Welcome! Two things to set up.</strong>
        <ol>
          <li>Your own dump of the game's RomFS (base game + latest update). In Citron, Eden or yuzu: right-click the game → <em>Dump RomFS</em>. In Ryujinx: right-click → <em>Extract Data → RomFS</em>.</li>
          <li>Where the merged mod goes, usually your emulator's mod folder.</li>
        </ol>
      </div>
    {/if}

    <section>
      <h2>Game files</h2>
      <p class="muted">The dumped <span class="mono">romfs</span> folder (it contains <span class="mono">asset/CharacterEditor.rdb</span>). Mods are always merged onto these clean files.</p>
      <div class="row">
        <span class="path mono truncate" class:unset={!s?.romfs} title={s?.romfs ?? ''}>{s?.romfs ?? 'Not set'}</span>
        <button class="btn" onclick={() => pickRomfs()}><Icon name="folder" size={15} />Browse…</button>
      </div>
      {#if !s?.romfs && dumps.length}
        <div class="row wrap-row">
          <span class="muted">Found:</span>
          {#each dumps as d (d)}<button class="btn" onclick={() => pickRomfs(d)}>{d}</button>{/each}
        </div>
      {/if}
      {#if s?.romfs}
        <div class="row">
          {#if snap?.index.loading}
            <span class="status"><span class="spinner"></span>Reading game files…</span>
          {:else if snap?.index.ready}
            <span class="status ok"><Icon name="check" size={15} stroke={2.4} />{snap.index.rdbs} RDB files, {snap.index.assets.toLocaleString()} assets</span>
          {:else if snap?.index.error}
            <span class="status bad"><Icon name="warn" size={15} />{snap.index.error}</span>
          {/if}
          <button class="btn ghost" disabled={snap?.index.loading} onclick={() => store.run(api.reindex)} title="Do this after updating the game and dumping it again"><Icon name="refresh" size={15} />Re-index</button>
        </div>
      {/if}
    </section>

    <section>
      <h2>Output</h2>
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
      <div class="row">
        <label class="switch-label">
          <input type="checkbox" checked={s?.output_subfolder} onchange={(e) => store.run(() => api.updateSettings({ output_subfolder: e.currentTarget.checked }))} />
          Put it in its own folder named
        </label>
        <input class="field" style="width: 240px" bind:value={mergedName} disabled={!s?.output_subfolder} onblur={saveName} onkeydown={(e) => e.key === 'Enter' && saveName()} aria-label="Merged mod folder name" />
      </div>
      <p class="muted small">Emulators need their own folder per mod; Atmosphere on a real Switch does not.</p>
      <div class="row">
        <span class="muted nowrap">Merged mod goes to</span>
        <span class="path mono truncate" class:unset={!snap?.merged_output} title={snap?.merged_output ?? ''}>{snap?.merged_output ?? 'Not set'}</span>
        {#if snap?.output_has_merge}
          <button class="btn" onclick={() => act.openFolder(snap?.merged_output)}>Open</button>
          <button class="btn danger" onclick={act.clearOutput}>Remove merged mod</button>
        {/if}
      </div>
    </section>

    <section>
      <h2>Appearance</h2>
      <div class="row">
        <div class="seg" role="radiogroup" aria-label="Theme">
          <button role="radio" aria-checked={s?.dark_mode} class:on={s?.dark_mode} onclick={() => store.run(() => api.updateSettings({ dark_mode: true }))}><Icon name="moon" size={15} />Dark</button>
          <button role="radio" aria-checked={!s?.dark_mode} class:on={!s?.dark_mode} onclick={() => store.run(() => api.updateSettings({ dark_mode: false }))}><Icon name="sun" size={15} />Light</button>
        </div>
        <div class="seg" role="radiogroup" aria-label="Accent colour">
          {#each [['malice', 'Malice'], ['ancient', 'Ancient'], ['sheikah', 'Sheikah']] as [id, label] (id)}
            <button role="radio" aria-checked={s?.accent === id} class:on={s?.accent === id} onclick={() => store.run(() => api.updateSettings({ accent: id }))}>
              <span class="swatch" data-accent-swatch={id}></span>{label}
            </button>
          {/each}
        </div>
      </div>
    </section>

    <section>
      <h2>Storage</h2>
      <div class="row">
        <span class="muted nowrap">Stored in</span>
        <span class="path mono truncate" title={snap?.app_dir}>{snap?.app_dir}</span>
        <button class="btn" onclick={() => act.openFolder(snap?.app_dir)}>Open</button>
      </div>
      <p class="muted small">An empty <span class="mono">portable.txt</span> next to the program keeps everything in an <span class="mono">aocmm-data</span> folder beside it instead.</p>
    </section>

    <section>
      <h2>About</h2>
      <p>AoC Mod Manager {snap?.version}. RDB format and merging approach based on
        <a href="https://github.com/SolidLink95/rdb_tool" onclick={(e) => { e.preventDefault(); act.openLink('https://github.com/SolidLink95/rdb_tool'); }}>SolidLink95's AoC merger</a> and
        <a href="https://github.com/Raytwo/rdb_tool" onclick={(e) => { e.preventDefault(); act.openLink('https://github.com/Raytwo/rdb_tool'); }}>Raytwo's rdb_tool</a>.
      </p>
    </section>
  </div>
</div>

<style>
  .scroll {
    flex: 1;
    overflow: auto;
  }
  .wrap {
    max-width: 860px;
    padding: var(--space-4) var(--space-5) 48px;
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }
  h1 {
    margin: 0;
    font-family: var(--font-display);
    font-size: 22px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  section {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  h2 {
    margin: 0;
    font-size: 16px;
    font-weight: 700;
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
  .nowrap {
    white-space: nowrap;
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
  .status {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .status.ok {
    color: var(--ok);
  }
  .status.bad {
    color: var(--danger);
  }
  .btn.selected {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .welcome {
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius);
    border: 1px solid var(--accent-line);
    background: var(--accent-soft);
    line-height: 1.5;
  }
  .welcome ol {
    margin: 6px 0 0;
    padding-left: 20px;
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
  .seg {
    display: inline-flex;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .seg button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 34px;
    padding: 0 14px;
    border: 0;
    border-right: 1px solid var(--line);
    background: transparent;
    font-weight: 600;
    cursor: pointer;
    transition: background var(--ease);
  }
  .seg button:last-child {
    border-right: 0;
  }
  .seg button:hover {
    background: var(--hover);
  }
  .seg button.on {
    background: var(--accent);
    color: var(--on-accent);
  }
  .swatch {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    box-shadow: 0 0 0 1px rgba(255, 255, 255, 0.4);
  }
  [data-accent-swatch='malice'] {
    background: #ff4f8b;
  }
  [data-accent-swatch='ancient'] {
    background: #ff9b3d;
  }
  [data-accent-swatch='sheikah'] {
    background: #45c8ff;
  }
</style>
