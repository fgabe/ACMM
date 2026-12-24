<script lang="ts">
  import { open } from '@tauri-apps/plugin-dialog';
  import { api, type RecompInstall } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import { store } from '../lib/store.svelte';
  import GameFiles from './GameFiles.svelte';
  import Modal from './Modal.svelte';
  import OutputFolder from './OutputFolder.svelte';

  const s = $derived(store.snap?.settings);
  const steps = $derived([
    { label: 'How you play', done: !!s?.target_mode },
    { label: 'Game files', done: !!s?.romfs },
    { label: 'Output folder', done: !!s?.output_dir },
  ]);
  const firstOpen = () => Math.max(0, steps.findIndex((x) => !x.done));
  let step = $state(firstOpen());
  let recomps = $state<RecompInstall[] | null>(null); // null until the search is done
  const found = $derived(recomps?.[0]);

  $effect(() => {
    api.detectRecomps().then((r) => (recomps = r)).catch(() => (recomps = []));
  });

  async function chooseRecomp(path?: string) {
    const dir = path ?? (await open({ title: 'Choose your Cataclysm Era folder', directory: true }));
    if (dir && (await store.run(() => api.setRecomp(dir)))) step = 1;
  }

  async function chooseEmulator() {
    const saved = await store.run(() => api.updateSettings({ target_mode: 'emulator' }).then(() => true));
    if (saved) step = 1;
  }

  function finish() {
    store.setupOpen = false;
    store.view = 'mods';
  }
</script>

{#snippet era()}
  <div class="choice">
    <div class="choice-head">
      <strong>Cataclysm Era (PC Recomp)</strong>
      <span class="tag">{found ? 'Recommended' : 'Coming soon'}</span>
    </div>
    <p class="muted">Native PC port with built-in 60+ FPS, resolution scaling, and graphics options. ACMM merges your mods, syncs <span class="mono">cataclysmera.ini</span>, and triggers code rebuilds when needed.</p>
    {#if found}
      <div class="actions">
        <button class="btn primary" onclick={() => chooseRecomp(found.root)}>
          <Icon name="play" size={14} />Use {found.root.split(/[\\/]/).pop() || 'Cataclysm Era'}
        </button>
        <button class="btn" onclick={() => chooseRecomp()}>Choose other folder…</button>
      </div>
    {/if}
  </div>
{/snippet}

{#snippet emulator()}
  <div class="choice">
    <div class="choice-head">
      <strong>Switch Emulator or Real Switch</strong>
    </div>
    <p class="muted">For Ryujinx, Eden, Citron, yuzu forks, or an Atmosphere SD card. Includes a panel for the community 60 FPS and graphics patches. They're optional, and can stutter or crash in some emulators.</p>
    <div class="actions">
      <button class="btn" class:primary={!found} onclick={chooseEmulator}>Continue with Emulator / Switch</button>
    </div>
  </div>
{/snippet}

<Modal title="Set up ACMM" width={640} onclose={() => (store.setupOpen = false)}>
  <ol class="steps">
    {#each steps as x, i (x.label)}
      <li>
        <button class:current={i === step} aria-current={i === step ? 'step' : undefined} disabled={i > 0 && !steps[0].done} onclick={() => (step = i)}>
          <span class="mark" class:done={x.done}>{#if x.done}<Icon name="check" size={13} stroke={2.6} />{:else}{i + 1}{/if}</span>
          {x.label}{#if x.done}<span class="sr-only">, done</span>{/if}
        </button>
      </li>
    {/each}
  </ol>

  {#if step === 0}
    <div class="choices">
      {#if found}{@render era()}{@render emulator()}{:else if recomps}{@render emulator()}{@render era()}{/if}
    </div>
  {:else if step === 1}
    <GameFiles />
  {:else}
    <OutputFolder />
  {/if}

  {#snippet footer()}
    <button class="btn ghost later" onclick={() => (store.setupOpen = false)}>Set up later</button>
    {#if step > 0}<button class="btn" onclick={() => step--}>Back</button>{/if}
    {#if step === 1}
      <button class="btn" class:primary={steps[1].done} disabled={!steps[1].done} onclick={() => step++}>Next</button>
    {:else if step === 2}
      <button class="btn" class:primary={steps[2].done} disabled={!steps[2].done} onclick={finish}>Finish</button>
    {/if}
  {/snippet}
</Modal>

<style>
  .steps {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-3);
  }
  .steps button {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-height: 34px;
    padding: 0 8px;
    border: 0;
    border-bottom: 2px solid transparent;
    background: transparent;
    color: var(--muted);
    font-weight: 600;
    cursor: pointer;
  }
  .steps button:hover:not(:disabled) {
    background: var(--hover);
  }
  .steps button:disabled {
    cursor: default;
  }
  .steps button.current {
    color: var(--text);
    border-bottom-color: var(--accent);
  }
  .mark {
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    border: 1px solid var(--line);
    border-radius: 50%;
    font-size: 12px;
  }
  .mark.done {
    color: var(--ok);
    border-color: var(--ok);
  }
  .choice p {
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
  .later {
    margin-right: auto;
  }
</style>
