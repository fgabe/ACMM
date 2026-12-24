<script lang="ts">
  import Modal from './Modal.svelte';
  import type { InstallTarget } from '../lib/api';
  import { store } from '../lib/store.svelte';

  const install = $derived(store.install);
  let chosen = $state<number[]>([0]);
  let kind = $state<'new' | 'add_option' | 'replace'>('new');
  let targetId = $state('');
  let replaceIdx = $state(0);
  let lastToken = 0;

  // Reset the dialog for each new install, defaulting to the mod from the same GameBanana page.
  $effect(() => {
    if (!install || install.token === lastToken) return;
    lastToken = install.token;
    chosen = [0];
    const ex = install.existing;
    targetId = install.option_of ?? ex?.id ?? store.mods[0]?.id ?? '';
    replaceIdx = ex?.same_file ?? 0;
    // Another part of a mod joins it; a part that can't (the mod has variants) goes alone.
    kind = install.option_of ? 'add_option' : !ex || (install.parts && !ex.takes_parts) ? 'new' : ex.same_file !== null ? 'replace' : 'add_option';
  });

  const targetMod = $derived(store.mods.find((m) => m.id === targetId));
  // Joining a mod that uses parts, or the page's mod when this file changes different things.
  const asPart = $derived(!!targetMod && (targetMod.parts || (!!install?.parts && targetId === install.existing?.id)));
  const targetOptions = $derived(targetMod ? (targetMod.options.length ? targetMod.options : ['Current content']) : []);

  function toggleChoice(i: number, on: boolean) {
    chosen = on ? [...new Set([...chosen, i])].sort((a, b) => a - b) : chosen.filter((c) => c !== i);
    if (kind === 'replace' && chosen.length > 1) kind = 'add_option';
  }

  function target(): InstallTarget {
    if (kind === 'new' || !targetId) return { kind: 'new' };
    if (kind === 'add_option') return { kind: 'add_option', id: targetId, part: asPart };
    return { kind: 'replace', id: targetId, option: replaceIdx };
  }

  const canInstall = $derived(!!install && chosen.length > 0 && (kind === 'replace' ? replaceIdx < targetOptions.length : kind === 'add_option' ? !!targetId : !!install.meta.name.trim()));

  function closeConfirm(ok: boolean) {
    const r = store.confirmReq;
    store.confirmReq = null;
    r?.resolve(ok);
  }

  function closePrompt(value: string | null) {
    const r = store.promptReq;
    store.promptReq = null;
    r?.resolve(value);
  }
</script>

{#if install}
  <Modal title={install.meta.source?.startsWith('GameBanana') ? 'Install from GameBanana' : 'Install mod'} width={580} onclose={() => store.finishInstall(null)}>
    <p class="muted mono truncate" title={install.source}>{install.source}</p>
    {#if install.preview && kind === 'new'}
      <img src={install.preview} alt="Preview for {install.meta.name}" class="preview" />
    {/if}

    {#if install.options.length > 1}
      <fieldset>
        <legend>This download has {install.options.length} variants. Pick the ones to install:</legend>
        <div class="options">
          {#each install.options as opt, i (i)}
            <label class="option">
              <input type="checkbox" checked={chosen.includes(i)} onchange={(e) => toggleChoice(i, e.currentTarget.checked)} />
              <span class="truncate">{opt}</span>
            </label>
          {/each}
        </div>
        <div class="row-links">
          <button class="link" onclick={() => install.options.forEach((_, i) => toggleChoice(i, true))}>Select all</button>
          <button class="link" onclick={() => (chosen = [])}>None</button>
          {#if chosen.length > 1}<span class="muted">· installs as one mod with {chosen.length} options</span>{/if}
        </div>
      </fieldset>
    {/if}

    {#if store.mods.length}
      <fieldset>
        <legend>Install as</legend>
        <label class="option"><input type="radio" name="kind" checked={kind === 'new'} onchange={() => (kind = 'new')} />A new mod</label>
        <label class="option">
          <input type="radio" name="kind" checked={kind === 'add_option'} onchange={() => (kind = 'add_option')} />
          {asPart ? (chosen.length > 1 ? 'New parts of' : 'A new part of') : chosen.length > 1 ? 'New options of' : 'A new option of'}
        </label>
        <label class="option" class:disabled={chosen.length > 1}>
          <input type="radio" name="kind" disabled={chosen.length > 1} checked={kind === 'replace'} onchange={() => (kind = 'replace')} />
          An update that replaces an option of
        </label>
        {#if kind !== 'new'}
          <div class="target">
            <select class="field" bind:value={targetId} aria-label="Mod">
              {#each store.mods as m (m.id)}<option value={m.id}>{m.name}</option>{/each}
            </select>
            {#if kind === 'replace'}
              <select class="field" bind:value={replaceIdx} aria-label="Option to replace">
                {#each targetOptions as o, i (i)}<option value={i}>{o}</option>{/each}
              </select>
            {/if}
          </div>
          {#if kind === 'add_option' && install.parts && targetId === install.existing?.id}
            <p class="hint muted">This file changes different things from what you have, so it's another part: both stay on, and you can turn each one off in the mod's Options tab.</p>
          {/if}
        {/if}
      </fieldset>
    {/if}

    {#if kind === 'new'}
      <div class="grid">
        <label for="in-name">Name</label>
        <input id="in-name" class="field" bind:value={install.meta.name} />
        <label for="in-version">Version</label>
        <input id="in-version" class="field" bind:value={install.meta.version} placeholder="1.0" />
        <label for="in-author">Author</label>
        <input id="in-author" class="field" bind:value={install.meta.author} />
        <label for="in-cat">Category</label>
        <input id="in-cat" class="field" list="cat-list" bind:value={install.meta.category} placeholder="Costumes, Weapons, Performance…" />
        <label for="in-url">Link</label>
        <input id="in-url" class="field" bind:value={install.meta.url} placeholder="https://gamebanana.com/mods/…" />
      </div>
      <label for="in-desc" class="eyebrow">Description</label>
      <textarea id="in-desc" class="field" rows="3" bind:value={install.meta.description}></textarea>
    {/if}
    {#snippet footer()}
      <button class="btn" onclick={() => store.finishInstall(null)}>Cancel</button>
      <button class="btn primary" disabled={!canInstall} onclick={() => store.finishInstall(chosen, target())}>
        {kind === 'replace' ? 'Update' : kind === 'add_option' ? 'Add' : 'Install'}
      </button>
    {/snippet}
  </Modal>
{/if}

{#if store.confirmReq}
  {@const c = store.confirmReq}
  <Modal title={c.title} onclose={() => closeConfirm(false)}>
    <p class="body">{c.body}</p>
    {#snippet footer()}
      <button class="btn" onclick={() => closeConfirm(false)}>{c.cancel}</button>
      <button class="btn {c.danger ? 'danger' : 'primary'}" onclick={() => closeConfirm(true)}>{c.confirm}</button>
    {/snippet}
  </Modal>
{/if}

{#if store.promptReq}
  {@const p = store.promptReq}
  <Modal title={p.title} onclose={() => closePrompt(null)}>
    <label for="prompt-in" class="eyebrow">{p.label}</label>
    <!-- svelte-ignore a11y_autofocus -->
    <input
      id="prompt-in"
      class="field"
      autofocus
      bind:value={p.value}
      onkeydown={(e) => e.key === 'Enter' && p.value.trim() && closePrompt(p.value.trim())}
    />
    {#snippet footer()}
      <button class="btn" onclick={() => closePrompt(null)}>Cancel</button>
      <button class="btn primary" disabled={!p.value.trim()} onclick={() => closePrompt(p.value.trim())}>{p.confirm}</button>
    {/snippet}
  </Modal>
{/if}

<style>
  .body {
    white-space: pre-line;
    overflow-wrap: anywhere;
  }
  .hint {
    margin: 4px 0 0;
    font-size: 12.5px;
    line-height: 1.45;
  }
  p {
    margin: 0;
  }
  .preview {
    width: 100%;
    max-height: 200px;
    object-fit: cover;
    border-radius: var(--radius);
  }
  fieldset {
    margin: 0;
    padding: var(--space-2) var(--space-3);
    border: 1px solid var(--line);
    border-radius: var(--radius);
  }
  legend {
    padding: 0 var(--space-1);
    font-weight: 600;
  }
  .options {
    max-height: 170px;
    overflow: auto;
    display: flex;
    flex-direction: column;
  }
  .option {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-height: 32px;
    cursor: pointer;
  }
  .option input {
    accent-color: var(--accent);
  }
  .option.disabled {
    color: var(--muted);
  }
  .row-links {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin-top: 4px;
    font-size: 12.5px;
  }
  .link {
    border: 0;
    background: transparent;
    padding: 0;
    color: var(--accent);
    cursor: pointer;
    font-weight: 600;
  }
  .target {
    display: flex;
    gap: var(--space-2);
    padding: 4px 0 4px 24px;
  }
  .target select {
    flex: 1;
    min-width: 0;
  }
  .grid {
    display: grid;
    grid-template-columns: 80px 1fr;
    gap: var(--space-2) var(--space-3);
    align-items: center;
  }
  .grid label {
    color: var(--muted);
  }
  textarea {
    width: 100%;
  }
</style>
