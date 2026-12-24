<script lang="ts">
  import { open, save } from '@tauri-apps/plugin-dialog';
  import Modal from './Modal.svelte';
  import Icon from '../lib/Icon.svelte';
  import { api, type ImportPreview } from '../lib/api';
  import { store } from '../lib/store.svelte';

  const mode = $derived(store.shareMode);
  const snap = $derived(store.snap);

  // Export
  let includePerf = $state(false);
  const mods = $derived(store.mods);
  const fromGb = $derived(mods.filter((m) => m.gb_id !== null).length);
  const localOnly = $derived(mods.length - fromGb);

  async function saveFile() {
    const path = await save({ title: 'Save profile', defaultPath: `${snap?.settings.current_profile ?? 'profile'}.acmm`, filters: [{ name: 'ACMM profile', extensions: ['acmm'] }] });
    if (path) await store.run(() => api.exportProfileFile(path, includePerf), 'Profile saved');
  }

  async function copyText() {
    const e = await store.run(() => api.exportProfile(includePerf));
    if (!e) return;
    try {
      await navigator.clipboard.writeText(e.text);
      store.toast('ok', 'Copied. Paste it anywhere; whoever has ACMM can import it.');
    } catch {
      store.toast('error', "Couldn't access the clipboard.");
    }
  }

  // Import
  let source = $state('');
  let preview = $state<ImportPreview | null>(null);
  let name = $state('');
  let applyPerf = $state(true);
  let busy = $state(false);

  async function load(src: string) {
    source = src;
    preview = (await store.run(() => api.importPreview(src))) ?? null;
    if (preview) name = preview.name;
  }

  async function openFile() {
    const p = await open({ title: 'Open a shared profile', filters: [{ name: 'ACMM profile', extensions: ['acmm', 'json'] }] });
    if (p) await load(p);
  }

  async function doImport() {
    busy = true;
    const done = await store.run(() => api.importProfile(source, name, applyPerf));
    busy = false;
    if (done) {
      const { profile, failed } = done;
      if (failed.length) store.toast('warn', `Imported as profile "${profile}" without ${failed.join(', ')}: the download failed, see Log. Import it again to retry.`);
      else store.toast('ok', `Imported as profile "${profile}". Apply to use it.`);
      close();
    }
  }

  function close() {
    store.shareMode = null;
  }

  const counts = $derived.by(() => {
    const c = { installed: 0, download: 0, missing: 0 };
    for (const m of preview?.mods ?? []) c[m.plan.kind]++;
    return c;
  });
</script>

{#if mode === 'export'}
  <Modal title="Share profile" width={520} onclose={close}>
    <p>Share <strong>{snap?.settings.current_profile}</strong>: its {mods.length} mod{mods.length === 1 ? '' : 's'}, their order, which are on, and the variant chosen for each.</p>
    <p class="muted small">
      {fromGb} from GameBanana will be downloaded automatically by whoever imports it.
      {#if localOnly}{localOnly} installed from your own files can't be, and will show as missing for them.{/if}
    </p>
    <label class="check-row"><input type="checkbox" bind:checked={includePerf} />Include my Performance panel settings</label>
    {#snippet footer()}
      <button class="btn" onclick={close}>Cancel</button>
      <button class="btn" onclick={copyText}>Copy as text</button>
      <button class="btn primary" onclick={saveFile}>Save file…</button>
    {/snippet}
  </Modal>
{:else if mode === 'import'}
  <Modal title="Import profile" width={580} onclose={close}>
    {#if !preview}
      <p class="muted">Paste a shared profile, or open a <span class="mono">.acmm</span> file.</p>
      <textarea class="field mono" rows="4" placeholder="ACMM1:…" bind:value={source}></textarea>
      <div class="row">
        <button class="btn" onclick={openFile}><Icon name="folder" size={15} />Open file…</button>
        <button class="btn primary" disabled={!source.trim()} onclick={() => load(source)}>Continue</button>
      </div>
    {:else}
      <div class="row">
        <label for="pname" class="muted nowrap">Profile name</label>
        <input id="pname" class="field" bind:value={name} />
      </div>
      {#if preview.game_version && snap?.settings.game_source?.version && preview.game_version !== snap.settings.game_source.version}
        <div class="notice warn">Made with game {preview.game_version}; yours is {snap.settings.game_source.version}. Some mods may not fit.</div>
      {/if}
      <p class="muted small">{counts.installed} already installed · {counts.download} to download · {counts.missing} unavailable</p>
      <ul class="plan">
        {#each preview.mods as m, i (i)}
          <li class:off={!m.enabled}>
            <span class="tag {m.plan.kind}">{m.plan.kind === 'installed' ? 'Installed' : m.plan.kind === 'download' ? 'Download' : 'Missing'}</span>
            <span class="truncate">{m.name}</span>
            {#if !m.enabled}<span class="muted small">off</span>{/if}
          </li>
        {/each}
      </ul>
      {#if preview.has_perf}
        <label class="check-row"><input type="checkbox" bind:checked={applyPerf} />Use their Performance panel settings</label>
      {/if}
      {#if busy && store.download}
        <div class="muted small">Downloading {store.download.file}… {Math.round((store.download.received / Math.max(store.download.total, 1)) * 100)}%</div>
      {/if}
    {/if}
    {#snippet footer()}
      <button class="btn" onclick={close} disabled={busy}>Cancel</button>
      {#if preview}
        <button class="btn primary" disabled={busy || !name.trim()} onclick={doImport}>
          {#if busy}<span class="spinner"></span>{/if}{counts.download ? `Download ${counts.download} & import` : 'Import'}
        </button>
      {/if}
    {/snippet}
  </Modal>
{/if}

<style>
  p {
    margin: 0;
    line-height: 1.5;
  }
  .small {
    font-size: 12.5px;
  }
  .nowrap {
    white-space: nowrap;
  }
  textarea {
    width: 100%;
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .row .field {
    flex: 1;
  }
  .check-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    cursor: pointer;
  }
  .check-row input {
    accent-color: var(--accent);
  }
  .plan {
    list-style: none;
    margin: 0;
    padding: 4px 0;
    max-height: 260px;
    overflow: auto;
    border: 1px solid var(--line);
    border-radius: var(--radius);
  }
  .plan li {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-height: 32px;
    padding: 0 var(--space-3);
  }
  .plan li.off .truncate {
    color: var(--muted);
  }
  .tag {
    flex-shrink: 0;
    width: 78px;
    text-align: center;
    padding: 1px 0;
    border-radius: var(--radius-sm);
    font-size: 11.5px;
    font-weight: 600;
    border: 1px solid var(--line);
  }
  .tag.installed {
    color: var(--ok);
  }
  .tag.download {
    color: var(--accent);
    border-color: var(--accent-line);
  }
  .tag.missing {
    color: var(--warn);
    border-color: var(--warn-line);
  }
  .notice {
    padding: 10px 12px;
    border-radius: var(--radius);
    font-size: 12.5px;
  }
  .notice.warn {
    border: 1px solid var(--warn-line);
    color: var(--warn);
  }
</style>
