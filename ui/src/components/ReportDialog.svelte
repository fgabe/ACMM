<script lang="ts">
  import Modal from './Modal.svelte';
  import * as act from '../lib/actions';
  import { store } from '../lib/store.svelte';

  async function copy() {
    try {
      await navigator.clipboard.writeText(store.report ?? '');
      store.toast('ok', 'Report copied');
      close();
    } catch {
      store.toast('error', "Couldn't access the clipboard. Select the text and copy it instead.");
    }
  }

  function close() {
    store.report = null;
  }
</script>

<Modal title="Report for a bug" width={680} onclose={close}>
  <p>Paste this where you ask for help. Your user name and anything that looks like a key are already left out, but give it a quick look before posting it in public.</p>
  <textarea class="field mono" rows="16" readonly aria-label="Report" value={store.report}></textarea>
  {#snippet footer()}
    <button class="btn" onclick={() => act.openFolder(store.snap?.app_dir)}>Open log folder</button>
    <button class="btn" onclick={() => act.openLink('https://github.com/fgabe/ACMM/issues/new?template=bug.yml')}>Open a GitHub issue</button>
    <button class="btn" onclick={close}>Close</button>
    <button class="btn primary" onclick={copy}>Copy</button>
  {/snippet}
</Modal>

<style>
  p {
    margin: 0;
    line-height: 1.5;
  }
  textarea {
    width: 100%;
    resize: vertical;
    white-space: pre;
  }
</style>
