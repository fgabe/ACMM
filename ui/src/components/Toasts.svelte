<script lang="ts">
  import Icon from '../lib/Icon.svelte';
  import { store } from '../lib/store.svelte';
</script>

<div class="toasts" aria-live="polite">
  {#each store.toasts as t (t.id)}
    <div class="toast {t.kind}" role={t.kind === 'error' ? 'alert' : 'status'}>
      <Icon name={t.kind === 'ok' ? 'check' : 'warn'} size={16} stroke={2.2} />
      <span>{t.text}</span>
      <button class="close" aria-label="Dismiss" onclick={() => (store.toasts = store.toasts.filter((x) => x.id !== t.id))}>
        <Icon name="x" size={14} />
      </button>
    </div>
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    right: var(--space-4);
    bottom: 40px;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    z-index: 60;
    max-width: min(460px, calc(100vw - 32px));
  }
  .toast {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 10px 10px 10px 12px;
    border-radius: var(--radius);
    background: var(--surface);
    border: 1px solid var(--line);
    border-left: 3px solid var(--ok);
    box-shadow: var(--shadow);
    animation: rise 160ms ease-out;
    user-select: text;
  }
  .toast.ok :global(svg) {
    color: var(--ok);
  }
  .toast.warn {
    border-left-color: var(--warn);
  }
  .toast.warn :global(svg) {
    color: var(--warn);
  }
  .toast.error {
    border-left-color: var(--danger);
  }
  .toast.error :global(svg) {
    color: var(--danger);
  }
  span {
    flex: 1;
    line-height: 1.4;
    word-break: break-word;
  }
  .close {
    border: 0;
    background: transparent;
    color: var(--muted);
    cursor: pointer;
    padding: 2px;
    border-radius: var(--radius-sm);
  }
  .close:hover {
    color: var(--text);
    background: var(--hover);
  }
  .close :global(svg) {
    color: inherit !important;
  }
  @keyframes rise {
    from {
      transform: translateY(8px);
      opacity: 0;
    }
  }
</style>
