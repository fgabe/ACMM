<script lang="ts">
  interface Props {
    images: string[];
    index?: number;
    alt?: string;
    onclose: () => void;
    onchange?: (index: number) => void;
  }

  let { images, index = 0, alt = 'Preview', onclose, onchange }: Props = $props();

  let current = $derived(Math.min(Math.max(0, index), Math.max(0, images.length - 1)));

  function step(delta: number) {
    if (images.length <= 1) return;
    const next = (current + delta + images.length) % images.length;
    onchange?.(next);
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      onclose();
    } else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      step(-1);
    } else if (e.key === 'ArrowRight') {
      e.preventDefault();
      step(1);
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<div
  class="backdrop"
  role="dialog"
  aria-modal="true"
  aria-label="Image viewer"
  tabindex="-1"
  onclick={(e) => {
    if (e.target === e.currentTarget) onclose();
  }}
  onkeydown={(e) => e.key === 'Escape' && onclose()}
>
  <button class="close" aria-label="Close" onclick={onclose}>×</button>

  {#if images.length > 1}
    <button class="nav prev" aria-label="Previous image" onclick={() => step(-1)}>‹</button>
  {/if}

  <img src={images[current]} alt={`${alt}${images.length > 1 ? ` (${current + 1} of ${images.length})` : ''}`} />

  {#if images.length > 1}
    <button class="nav next" aria-label="Next image" onclick={() => step(1)}>›</button>
    <div class="counter">{current + 1} / {images.length}</div>
  {/if}
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 80;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 40px 64px;
    background: rgba(6, 7, 10, 0.88);
  }
  img {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
    border-radius: var(--radius);
    box-shadow: var(--shadow);
    user-select: none;
  }
  .close,
  .nav {
    position: fixed;
    border: 1px solid rgba(255, 255, 255, 0.16);
    background: rgba(18, 20, 26, 0.82);
    color: #fff;
    cursor: pointer;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: background var(--ease), border-color var(--ease);
  }
  .close:hover,
  .nav:hover {
    background: rgba(34, 38, 48, 0.95);
    border-color: rgba(255, 255, 255, 0.35);
  }
  .close {
    top: 16px;
    right: 16px;
    width: 36px;
    height: 36px;
    border-radius: 50%;
    font-size: 22px;
    line-height: 1;
  }
  .nav {
    top: 50%;
    transform: translateY(-50%);
    width: 42px;
    height: 56px;
    border-radius: var(--radius);
    font-size: 28px;
    line-height: 1;
  }
  .prev {
    left: 16px;
  }
  .next {
    right: 16px;
  }
  .counter {
    position: fixed;
    bottom: 16px;
    left: 50%;
    transform: translateX(-50%);
    padding: 4px 12px;
    border-radius: 999px;
    background: rgba(18, 20, 26, 0.82);
    border: 1px solid rgba(255, 255, 255, 0.16);
    color: #fff;
    font-size: 12.5px;
    font-variant-numeric: tabular-nums;
  }
</style>
