<script lang="ts">
  import Modal from './Modal.svelte';
  import { store } from '../lib/store.svelte';

  const install = $derived(store.install);
  let choice = $state(0);
  let lastToken = 0;

  // Reset the option picker for each new install.
  $effect(() => {
    if (install && install.token !== lastToken) {
      lastToken = install.token;
      choice = 0;
    }
  });

  function pickOption(i: number) {
    if (!install) return;
    choice = i;
    const label = install.options[i];
    const suffix = label.split('/').pop() ?? label;
    const base = install.meta.name.replace(/ \(.*\)$/, '');
    install.meta.name = suffix === '.' || suffix.toLowerCase() === base.toLowerCase() ? base : `${base} (${suffix})`;
  }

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
  <Modal title="Install mod" width={560} onclose={() => store.finishInstall(null)}>
    <p class="muted mono truncate" title={install.source}>{install.source}</p>
    {#if install.preview}
      <img src={install.preview} alt="Preview for {install.meta.name}" class="preview" />
    {/if}
    {#if install.options.length > 1}
      <fieldset>
        <legend>This download has {install.options.length} options. Pick one:</legend>
        <div class="options">
          {#each install.options as opt, i (i)}
            <label class="option">
              <input type="radio" name="opt" checked={choice === i} onchange={() => pickOption(i)} />
              <span class="truncate">{opt}</span>
            </label>
          {/each}
        </div>
      </fieldset>
    {/if}
    <div class="grid">
      <label for="in-name">Name</label>
      <input id="in-name" class="field" bind:value={install.meta.name} />
      <label for="in-version">Version</label>
      <input id="in-version" class="field" bind:value={install.meta.version} placeholder="1.0" />
      <label for="in-author">Author</label>
      <input id="in-author" class="field" bind:value={install.meta.author} />
      <label for="in-cat">Category</label>
      <input id="in-cat" class="field" bind:value={install.meta.category} placeholder="Costumes, Weapons, Performance…" />
      <label for="in-url">Link</label>
      <input id="in-url" class="field" bind:value={install.meta.url} placeholder="https://gamebanana.com/mods/…" />
    </div>
    <label for="in-desc" class="eyebrow">Description</label>
    <textarea id="in-desc" class="field" rows="3" bind:value={install.meta.description}></textarea>
    {#snippet footer()}
      <button class="btn" onclick={() => store.finishInstall(null)}>Cancel</button>
      <button class="btn primary" disabled={!install.meta.name.trim()} onclick={() => store.finishInstall(choice)}>Install</button>
    {/snippet}
  </Modal>
{/if}

{#if store.confirmReq}
  {@const c = store.confirmReq}
  <Modal title={c.title} onclose={() => closeConfirm(false)}>
    <p>{c.body}</p>
    {#snippet footer()}
      <button class="btn" onclick={() => closeConfirm(false)}>Cancel</button>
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
