<script lang="ts">
  import { open } from '@tauri-apps/plugin-dialog';
  import { api, type LauncherStatus, type RecompInstall } from '../lib/api';
  import * as act from '../lib/actions';
  import GameFiles from '../components/GameFiles.svelte';
  import OutputFolder from '../components/OutputFolder.svelte';
  import Icon from '../lib/Icon.svelte';
  import { store } from '../lib/store.svelte';

  let recomps = $state<RecompInstall[]>([]);
  // Cataclysm Era isn't out yet: it can only be picked where it's already installed.
  const hasRecomp = $derived(store.isRecomp || recomps.length > 0);
  let launcher = $state<LauncherStatus | null>(null);
  const isWindows = navigator.userAgent.includes('Windows');

  const snap = $derived(store.snap);
  const s = $derived(snap?.settings);

  $effect(() => {
    api.detectRecomps().then((r) => (recomps = r));
    api.launcherStatus().then((l) => (launcher = l));
  });

  async function pickRecomp(path?: string) {
    const dir = path ?? (await open({ title: 'Choose your Cataclysm Era folder', directory: true }));
    if (dir) await store.run(() => api.setRecomp(dir), 'Cataclysm Era folder set');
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

</script>

<div class="scroll">
  <div class="wrap">
    <h1>Settings</h1>

    {#if !s?.romfs || !s.output_dir}
      <div class="welcome">
        <span><strong>Setup isn't finished.</strong> Still needed: {[!s?.romfs && 'your game files', !s?.output_dir && 'the output folder'].filter(Boolean).join(' and ')}.</span>
        <button class="btn" onclick={() => (store.setupOpen = true)}>Continue setup</button>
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
      <GameFiles />
    </section>

    <section>
      <h2>Output</h2>
      <OutputFolder />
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
  .welcome {
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius);
    border: 1px solid var(--accent-line);
    background: var(--accent-soft);
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2) var(--space-4);
    line-height: 1.5;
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
