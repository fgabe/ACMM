<script lang="ts">
  import { open } from '@tauri-apps/plugin-dialog';
  import { api } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import { store } from '../lib/store.svelte';

  let dumps = $state<string[]>([]);
  let hints = $state<{ files: string[]; keys: string[] }>({ files: [], keys: [] });
  let keysPath = $state('');
  let mode = $state<'files' | 'dump' | null>(null);
  let reading = $state(false);

  const snap = $derived(store.snap);
  const s = $derived(snap?.settings);

  $effect(() => {
    api.detectDumps().then((d) => (dumps = d));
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

  async function pickRomfs(path?: string) {
    const dir = path ?? (await open({ title: 'Choose the game romfs folder', directory: true }));
    if (dir) await store.run(() => api.setRomfs(dir), 'Game files set');
  }
</script>

<div class="stack">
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
      <button class="btn" class:primary={!keysPath} onclick={pickKeys}>{keysPath ? 'Change…' : 'Choose…'}</button>
    </div>
    <div class="row wrap-row">
      <button class="btn" class:primary={!s?.romfs && !!keysPath} disabled={reading || !keysPath} onclick={pickFiles}><Icon name="folder" size={15} />Choose files…</button>
      {#each hints.files.filter((f) => !s?.game_source?.files.includes(f)) as f (f)}
        <button class="btn" disabled={reading || !keysPath} title={f} onclick={() => useFiles([f])}>Use {fileName(f)}</button>
      {/each}
    </div>
    {#if !keysPath}
      <p class="muted small">Choose your <span class="mono">prod.keys</span> first: it's the file your emulator uses to open the game.</p>
    {/if}
    <p class="muted small">Pick the base game and its update together (a combined XCI holds both). Your files are only read, never changed. The app keeps just the 8 RDB files it needs (about 14 MB) and reads the files again when they change.</p>
  {:else if mode === 'dump'}
    <p class="muted">A folder with the game's <span class="mono">asset/*.rdb</span> files: a full RomFS dump, or just those 8 files (about 14 MB). In Citron, Eden or yuzu: right-click the game → <em>Dump RomFS</em>.</p>
    <details class="howto">
      <summary>Playing on a Switch, with no game files on this computer?</summary>
      <ol>
        <li>On the Switch, open nxdumptool → Age of Calamity → RomFS options, set <em>Use update</em> to your installed update, and dump the RomFS.</li>
        <li>Copy <span class="mono">SD:/switch/nxdumptool/RomFS/…/asset/*.rdb</span> (the 8 small <span class="mono">.rdb</span> files, not the big <span class="mono">.rdb.bin</span> ones) into an <span class="mono">asset</span> folder on this computer, then delete the dump from the SD card.</li>
        <li>Pick that folder here, and choose <em>Switch SD card…</em> as the output.</li>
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
</style>
