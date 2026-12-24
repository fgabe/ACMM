<script lang="ts">
  import type { Snippet } from 'svelte';
  import Toasts from './Toasts.svelte';

  let { title, width = 440, onclose, children, footer }: { title: string; width?: number; onclose: () => void; children: Snippet; footer: Snippet } = $props();
  let dialog: HTMLDialogElement;

  $effect(() => {
    dialog.showModal();
    return () => dialog.close();
  });
</script>

<dialog
  bind:this={dialog}
  style:width="min({width}px, calc(100vw - 32px))"
  aria-labelledby="modal-title"
  oncancel={(e) => {
    e.preventDefault();
    onclose();
  }}
>
  <h2 id="modal-title">{title}</h2>
  <div class="body">{@render children()}</div>
  <div class="footer">{@render footer()}</div>
  <!-- An open dialog covers and disables the app's own toasts, so show them here too. -->
  <Toasts />
</dialog>

<style>
  dialog {
    padding: 0;
    border: 1px solid var(--line);
    border-radius: var(--radius-lg);
    background: var(--surface);
    color: var(--text);
    box-shadow: var(--shadow);
    max-height: calc(100vh - 48px);
    display: flex;
    flex-direction: column;
  }
  dialog::backdrop {
    background: var(--overlay);
  }
  h2 {
    margin: 0;
    padding: var(--space-4) var(--space-4) var(--space-2);
    font-size: 21px;
    letter-spacing: 0.03em;
  }
  .body {
    padding: var(--space-2) var(--space-4);
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  /* Too tall for the window: scroll, instead of squashing the rows. */
  .body > :global(*) {
    flex-shrink: 0;
  }
  .footer {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-4) var(--space-4);
  }
</style>
