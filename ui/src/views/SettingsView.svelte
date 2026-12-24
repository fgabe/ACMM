<script lang="ts">
  import { open } from '@tauri-apps/plugin-dialog';
  import { api, type Emulator, type LauncherStatus, type RecompInstall } from '../lib/api';
  import * as act from '../lib/actions';
  import Icon from '../lib/Icon.svelte';
  import { store } from '../lib/store.svelte';

  const TITLE_ID = '01002B00111A2000';
  let emulators = $state<Emulator[]>([]);
  let recomps = $state<RecompInstall[]>([]);
  // Cataclysm Era isn't out yet: it can only be picked where it's already installed.
  const hasRecomp = $derived(store.isRecomp || recomps.length > 0);
  let dumps = $state<string[]>([]);
  let mergedName = $state('');
  let hints = $state<{ files: string[]; keys: string[] }>({ files: [], keys: [] });
  let keysPath = $state('');
  let mode = $state<'files' | 'dump' | null>(null);
  let reading = $state(false);
  let launcher = $state<LauncherStatus | null>(null);
  const isWindows = navigator.userAgent.includes('Windows');

  const snap = $derived(store.snap);
  const s = $derived(snap?.settings);

  $effect(() => {
    api.detectEmulators().then((e) => (emulators = e));
    api.detectRecomps().then((r) => (recomps = r));
    api.detectDumps().then((d) => (dumps = d));
    api.launcherStatus().then((l) => (launcher = l));
    api.detectGameFiles().then((h) => {
      hints = h;
      if (!keysPath) keysPath = h.keys[0] ?? '';
    });
  });
  $effect(() => {
    if (mode === null && s) mode = s.romfs && !s.game_source ? 'dump' : 'files';
    if (s?.game_source && !keysPath) keysPath = s.game_source.keys;
  });

  const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;

  async function useFiles(files: string[]) {
    if (!keysPath) {
      store.toast('error', 'Choose your prod.keys file first.');
      return;
    }
    reading = true;
    const src = await store.run(() => api.setGameFiles(files, keysPath));
    reading = false;
    if (src) store.toast('ok', `Read game version ${src.version ?? '?'} from your files`);
  }

  async function pickFiles() {
    const picked = await open({ title: 'Choose your game files (base game, update, DLC)', multiple: true, filters: [{ name: 'Switch games', extensions: ['xci', 'nsp'] }] });
    if (picked?.length) await useFiles(picked);
  }

  async function pickKeys() {
    const k = await open({ title: 'Choose prod.keys', filters: [{ name: 'Keys', extensions: ['keys'] }] });
    if (k) keysPath = k;
  }
  // A string, so other changes don't reset what's being typed.
  const savedName = $derived(s?.merged_name ?? '');
  $effect(() => {
    mergedName = savedName;
  });

  async function pickRomfs(path?: string) {
    const dir = path ?? (await open({ title: 'Choose the game romfs folder', directory: true }));
    if (dir) await store.run(() => api.setRomfs(dir), 'Game files set');
  }

  async function pickRecomp(path?: string) {
    const dir = path ?? (await open({ title: 'Choose your Cataclysm Era folder', directory: true }));
    if (dir) await store.run(() => api.setRecomp(dir), 'Cataclysm Era folder set');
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

  async function addLauncher() {
    const l = await store.run(() => api.installLauncher());
    if (l) {
      launcher = l;
      store.toast('ok', isWindows ? 'ACMM is in the Start menu' : 'ACMM is in your app menu');
    }
  }

  async function removeLauncher() {
    const l = await store.run(() => api.removeLauncher());
    if (l) launcher = l;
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
          <li>Your game: point the app at your own <span class="mono">.xci</span>/<span class="mono">.nsp</span> (with the latest update) and your <span class="mono">prod.keys</span>. Files your emulator already knows about are listed below.</li>
          <li>Where the merged mod goes, usually your emulator's mod folder.</li>
        </ol>
      </div>
    {/if}

    <section>
      <h2>Target</h2>
      <p class="muted">Choose whether you are modding Cataclysm Era (PC Recomp) or an emulator / Switch.</p>
      <div class="seg" role="radiogroup" aria-label="Target">
        <button role="radio" aria-checked={store.isRecomp} class:on={store.isRecomp} disabled={!hasRecomp} onclick={() => store.run(() => api.updateSettings({ target_mode: 'recomp' }))}>Cataclysm Era {hasRecomp ? '(PC Recomp)' : '(coming soon)'}</button>
        <button role="radio" aria-checked={!store.isRecomp} class:on={!store.isRecomp} onclick={() => store.run(() => api.updateSettings({ target_mode: 'emulator' }))}>Emulator / Switch</button>
      </div>
      {#if store.isRecomp}
        <div class="row">
          <span class="muted nowrap">Cataclysm Era folder</span>
          <span class="path mono truncate" class:unset={!s?.recomp_dir} title={s?.recomp_dir ?? ''}>{s?.recomp_dir ?? 'Not set'}</span>
          <button class="btn" onclick={() => pickRecomp()}><Icon name="folder" size={15} />Browse…</button>
        </div>
        {#if recomps.length}
          <div class="row wrap-row">
            <span class="muted">Found:</span>
            {#each recomps.filter((r) => r.root !== s?.recomp_dir) as r (r.root)}
              <button class="btn" onclick={() => pickRecomp(r.root)}>{r.root}</button>
            {/each}
          </div>
        {/if}
      {/if}
    </section>

    <section>
      <h2>Game files</h2>
      <p class="muted">Mods are always merged onto clean copies of the game's files. The app reads them from your game dump.</p>
      <div class="seg" role="radiogroup" aria-label="Game source">
        <button role="radio" aria-checked={mode === 'files'} class:on={mode === 'files'} onclick={() => (mode = 'files')}>Game files (.xci / .nsp)</button>
        <button role="radio" aria-checked={mode === 'dump'} class:on={mode === 'dump'} onclick={() => (mode = 'dump')}>RomFS dump folder</button>
      </div>

      {#if mode === 'files'}
        {#if s?.game_source}
          <div class="source">
            <div class="src-head">
              <span class="status ok"><Icon name="check" size={15} stroke={2.4} />Game {s.game_source.version ?? '?'}</span>
              {#if s.game_source.build_id}<span class="mono muted" title="Executable build id">build {s.game_source.build_id.slice(0, 16)}…</span>{/if}
              <span class="muted">{s.game_source.dlc_packs.length ? `DLC pack ${s.game_source.dlc_packs.join(', ')}` : 'no DLC'}</span>
            </div>
            {#each s.game_source.files as f (f)}<div class="mono truncate soft" title={f}>{fileName(f)}</div>{/each}
          </div>
        {/if}
        <div class="row">
          <label for="keys" class="muted nowrap">Keys</label>
          <span id="keys" class="path mono truncate" class:unset={!keysPath} title={keysPath}>{keysPath || 'prod.keys not found'}</span>
          <button class="btn" onclick={pickKeys}>Change…</button>
        </div>
        <div class="row wrap-row">
          <button class="btn primary" disabled={reading || !keysPath} onclick={pickFiles}><Icon name="folder" size={15} />Choose files…</button>
          {#each hints.files.filter((f) => !s?.game_source?.files.includes(f)) as f (f)}
            <button class="btn" disabled={reading || !keysPath} title={f} onclick={() => useFiles([f])}>Use {fileName(f)}</button>
          {/each}
        </div>
        <p class="muted small">Pick the base game and its update together (a combined XCI holds both). Your files are only read, never changed. The app keeps just the 8 RDB files it needs (about 14 MB) and reads the files again when they change.</p>
      {:else if mode === 'dump'}
        <p class="muted">A folder with the game's <span class="mono">asset/*.rdb</span> files: a full RomFS dump, or just those 8 files (about 14 MB). In Citron, Eden or yuzu: right-click the game → <em>Dump RomFS</em>.</p>
        <details class="howto">
          <summary>Playing on a Switch, with no game files on this computer?</summary>
          <ol>
            <li>On the Switch, open nxdumptool → Age of Calamity → RomFS options, set <em>Use update</em> to your installed update, and dump the RomFS.</li>
            <li>Copy <span class="mono">SD:/switch/nxdumptool/RomFS/…/asset/*.rdb</span> (the 8 small <span class="mono">.rdb</span> files, not the big <span class="mono">.rdb.bin</span> ones) into an <span class="mono">asset</span> folder on this computer, then delete the dump from the SD card.</li>
            <li>Pick that folder here, and choose <em>Switch SD card…</em> under Output below.</li>
          </ol>
        </details>
        <div class="row">
          <span class="path mono truncate" class:unset={!s?.romfs || !!s?.game_source} title={s?.game_source ? '' : (s?.romfs ?? '')}>{s?.romfs && !s.game_source ? s.romfs : 'Not set'}</span>
          <button class="btn" onclick={() => pickRomfs()}><Icon name="folder" size={15} />Browse…</button>
        </div>
        {#if dumps.length}
          <div class="row wrap-row">
            <span class="muted">Found:</span>
            {#each dumps.filter((d) => d !== s?.romfs) as d (d)}<button class="btn" onclick={() => pickRomfs(d)}>{d}</button>{/each}
          </div>
        {/if}
      {/if}

      {#if s?.romfs || reading}
        <div class="row">
          {#if reading || snap?.index.loading}
            <span class="status"><span class="spinner"></span>Reading game files…</span>
          {:else if snap?.index.ready}
            <span class="status ok"><Icon name="check" size={15} stroke={2.4} />{snap.index.rdbs} RDB files, {snap.index.assets.toLocaleString()} assets</span>
          {:else if snap?.index.error}
            <span class="status bad"><Icon name="warn" size={15} />{snap.index.error}</span>
          {/if}
          <button class="btn ghost" disabled={snap?.index.loading} onclick={() => store.run(api.reindex)} title="Read the game files again"><Icon name="refresh" size={15} />Re-index</button>
        </div>
      {/if}
    </section>

    <section>
      <h2>Output</h2>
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
    </section>

    <section>
      <h2>Appearance</h2>
      <div class="row">
        <div class="seg" role="radiogroup" aria-label="Theme">
          <button role="radio" aria-checked={s?.dark_mode} class:on={s?.dark_mode} onclick={() => store.run(() => api.updateSettings({ dark_mode: true }))}><Icon name="moon" size={15} />Dark</button>
          <button role="radio" aria-checked={!s?.dark_mode} class:on={!s?.dark_mode} onclick={() => store.run(() => api.updateSettings({ dark_mode: false }))}><Icon name="sun" size={15} />Light</button>
        </div>
        <div class="seg" role="radiogroup" aria-label="Accent colour">
          {#each [['malice', 'Malice'], ['ancient', 'Ancient'], ['sheikah', 'Sheikah'], ['mono', 'Mono']] as [id, label] (id)}
            <button role="radio" aria-checked={s?.accent === id} class:on={s?.accent === id} onclick={() => store.run(() => api.updateSettings({ accent: id }))}>
              <span class="swatch" data-accent-swatch={id}></span>{label}
            </button>
          {/each}
        </div>
      </div>
    </section>

    {#if launcher?.supported}
      <section>
        <h2>{isWindows ? 'Start menu' : 'App menu'}</h2>
        {#if launcher.installed && launcher.current}
          <div class="row">
            <span class="ok-text"><Icon name="check" size={15} stroke={2.4} />ACMM is in your {isWindows ? 'Start menu' : 'app menu'}.</span>
            <button class="btn" onclick={removeLauncher}>Remove</button>
          </div>
        {:else if launcher.installed}
          <div class="row">
            <span class="muted">The menu entry starts a different copy of ACMM.</span>
            <button class="btn primary" onclick={addLauncher}>Point it to this copy</button>
            <button class="btn" onclick={removeLauncher}>Remove</button>
          </div>
        {:else if launcher.system}
          <p class="muted">ACMM's installer already added it to your app menu.</p>
        {:else}
          <div class="row">
            <span class="muted">Start ACMM from your {isWindows ? 'Start menu' : 'app launcher'} like any other app.</span>
            <button class="btn primary" onclick={addLauncher}><Icon name="plus" size={15} />Add ACMM to the {isWindows ? 'Start menu' : 'app menu'}</button>
          </div>
          {#if !isWindows}<p class="muted small">If you move the AppImage, ACMM updates the entry the next time you open it.</p>{/if}
        {/if}
      </section>
    {/if}

    <section>
      <h2>Storage</h2>
      <div class="row">
        <span class="muted nowrap">Stored in</span>
        <span class="path mono truncate" title={snap?.app_dir}>{snap?.app_dir}</span>
        <button class="btn" onclick={() => act.openFolder(snap?.app_dir)}>Open</button>
      </div>
      <p class="muted small">An empty <span class="mono">portable.txt</span> next to the program keeps everything in an <span class="mono">acmm-data</span> folder beside it instead.</p>
    </section>

    <section>
      <h2>About</h2>
      <div class="row">
        <span class="muted">ACMM {snap?.version}</span>
        <button class="btn" onclick={() => (store.aboutOpen = true)}>About ACMM…</button>
      </div>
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
    font-size: 22px;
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
  .ok-text {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--ok);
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
  .source {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--field);
  }
  .src-head {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin-bottom: 4px;
  }
  .soft {
    color: var(--text-soft);
  }
  .howto {
    font-size: 13px;
    line-height: 1.5;
    color: var(--text-soft);
  }
  .howto summary {
    cursor: pointer;
    color: var(--accent);
    font-weight: 600;
  }
  .howto ol {
    margin: 6px 0 0;
    padding-left: 20px;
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
  .swatch {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--text) 30%, transparent);
  }
  .seg button.on .swatch {
    box-shadow: 0 0 0 1.5px var(--on-accent);
  }
  [data-accent-swatch='malice'] {
    background: #b3203c;
  }
  [data-accent-swatch='ancient'] {
    background: #ff9b3d;
  }
  [data-accent-swatch='sheikah'] {
    background: #45c8ff;
  }
  /* White in dark mode, black in light mode: whatever the text colour is. */
  [data-accent-swatch='mono'] {
    background: var(--text);
  }
</style>
