<script lang="ts">
  import { open } from '@tauri-apps/plugin-dialog';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { api, RECOMP_GITHUB_URL, type RecompInstall } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import { store } from '../lib/store.svelte';

  let step = $state<'pick' | 'emu-note'>('pick');
  let recomps = $state<RecompInstall[]>([]);

  $effect(() => {
    api.detectRecomps().then((r) => (recomps = r)).catch(() => {});
  });

  async function chooseRecomp(path?: string) {
    if (path) {
      const info = await store.run(() => api.setRecomp(path));
      if (info) {
        store.toast('ok', 'Target set to Cataclysm Era');
        store.view = store.snap?.settings.romfs ? 'mods' : 'settings';
      }
      return;
    }
    const dir = await open({ title: 'Choose your Cataclysm Era folder', directory: true });
    if (dir) {
      const info = await store.run(() => api.setRecomp(dir));
      if (info) {
        store.toast('ok', 'Target set to Cataclysm Era');
        store.view = store.snap?.settings.romfs ? 'mods' : 'settings';
      }
      return;
    }
    await store.run(() => api.updateSettings({ target_mode: 'recomp' }));
    store.view = 'settings';
  }

  async function confirmEmulator() {
    await store.run(() => api.updateSettings({ target_mode: 'emulator' }));
    store.view = store.snap?.settings.romfs ? 'mods' : 'settings';
  }
</script>

<div class="backdrop">
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="welcome-title">
    <div class="head">
      <h2 id="welcome-title">{step === 'pick' ? 'How are you playing Age of Calamity?' : 'Before you use an emulator'}</h2>
      <p class="muted">You can switch this anytime in Settings.</p>
    </div>

    {#if step === 'pick'}
      <div class="choices">
        <div class="choice">
          <div class="choice-head">
            <strong>Cataclysm Era (PC Recomp)</strong>
            <span class="tag">Recommended</span>
          </div>
          <p class="muted">Native PC port with built-in 60+ FPS, resolution scaling, and graphics options. ACMM merges your mods, syncs <span class="mono">aoc.ini</span>, and triggers code rebuilds when needed.</p>
          <div class="actions">
            {#if recomps.length > 0}
              <button class="btn primary" onclick={() => chooseRecomp(recomps[0].root)}>
                <Icon name="play" size={14} />Use {recomps[0].root.split(/[\\/]/).pop() || 'Cataclysm Era'}
              </button>
              <button class="btn" onclick={() => chooseRecomp()}>Choose other folder…</button>
            {:else}
              <button class="btn primary" onclick={() => chooseRecomp()}>
                <Icon name="folder" size={14} />Select Cataclysm Era folder…
              </button>
            {/if}
          </div>
        </div>

        <div class="choice">
          <div class="choice-head">
            <strong>Switch Emulator or Real Switch</strong>
          </div>
          <p class="muted">For Ryujinx, Eden, Citron, yuzu forks, or an Atmosphere SD card. Includes the GameBanana Performance patches panel.</p>
          <div class="actions">
            <button class="btn" onclick={() => (step = 'emu-note')}>Continue with Emulator / Switch</button>
          </div>
        </div>
      </div>
    {:else}
      <div class="disclaimer">
        <p><strong>Heads up on emulator performance patches:</strong></p>
        <p class="muted">
          The community 60 FPS and graphics <span class="mono">.pchtxt</span> patches on GameBanana have known issues on Switch emulators (frame-pacing quirks, crashes in some scenes, and heavy CPU/GPU overhead).
        </p>
        <p class="muted">
          If you want a smoother native PC experience, <strong>Cataclysm Era</strong> (the static recompilation) may be worth a look:
        </p>
        <button class="btn link-btn" onclick={() => openUrl(RECOMP_GITHUB_URL)}>
          <Icon name="external" size={14} />{RECOMP_GITHUB_URL}
        </button>
      </div>
      <div class="foot">
        <button class="btn" onclick={() => (step = 'pick')}>Back</button>
        <button class="btn primary" onclick={confirmEmulator}>Continue with Emulator / Switch</button>
      </div>
    {/if}
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-4);
    background: var(--overlay);
  }
  .dialog {
    width: min(560px, 100%);
    background: var(--surface);
    border: 1px solid var(--line);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow);
    padding: var(--space-5);
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }
  .head h2 {
    margin: 0 0 4px;
    font-size: 18px;
  }
  .head p,
  .choice p,
  .disclaimer p {
    margin: 0;
    line-height: 1.5;
  }
  .choices {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  .choice {
    padding: var(--space-3) var(--space-4);
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--bg);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  .choice-head {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .tag {
    font-size: 11px;
    font-weight: 600;
    padding: 1px 7px;
    border-radius: 999px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-line);
    color: var(--accent);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin-top: 4px;
  }
  .disclaimer {
    padding: var(--space-3) var(--space-4);
    border: 1px solid var(--warn-line);
    background: var(--warn-soft);
    border-radius: var(--radius);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  .link-btn {
    align-self: flex-start;
  }
  .foot {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
  }
</style>
