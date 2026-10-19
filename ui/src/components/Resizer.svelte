<script lang="ts">
  // A drag handle that resizes the panel next to it. `size` is the panel's width (axis x)
  // or height (axis y); `reverse` when the panel sits after the handle (right of / below),
  // so dragging towards it shrinks it. Double-click resets; arrow keys nudge.
  let {
    size = $bindable(),
    axis,
    min,
    max,
    initial,
    reverse = false,
    label,
  }: { size: number; axis: 'x' | 'y'; min: number; max: () => number; initial: number; reverse?: boolean; label: string } = $props();

  let start: { pos: number; size: number } | null = $state(null);

  const clamp = (v: number) => Math.round(Math.min(Math.max(v, min), Math.max(min, max())));

  function down(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    start = { pos: axis === 'x' ? e.clientX : e.clientY, size };
  }

  function move(e: PointerEvent) {
    if (!start) return;
    const d = (axis === 'x' ? e.clientX : e.clientY) - start.pos;
    size = clamp(start.size + (reverse ? -d : d));
  }

  function key(e: KeyboardEvent) {
    const step = e.shiftKey ? 64 : 16;
    const grow = axis === 'x' ? (reverse ? 'ArrowLeft' : 'ArrowRight') : reverse ? 'ArrowUp' : 'ArrowDown';
    const shrink = axis === 'x' ? (reverse ? 'ArrowRight' : 'ArrowLeft') : reverse ? 'ArrowDown' : 'ArrowUp';
    if (e.key === grow) size = clamp(size + step);
    else if (e.key === shrink) size = clamp(size - step);
    else return;
    e.preventDefault();
  }
</script>

<!-- A focusable separator is the ARIA pattern for a resizable splitter (it takes keys), which Svelte's rule doesn't recognise. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class="resizer {axis}"
  class:active={start !== null}
  role="separator"
  aria-orientation={axis === 'x' ? 'vertical' : 'horizontal'}
  aria-label={label}
  aria-valuenow={size}
  aria-valuemin={min}
  tabindex="0"
  title="Drag to resize · double-click to reset"
  onpointerdown={down}
  onpointermove={move}
  onpointerup={() => (start = null)}
  onpointercancel={() => (start = null)}
  ondblclick={() => (size = clamp(initial))}
  onkeydown={key}
></div>

<style>
  .resizer {
    position: relative;
    z-index: 3;
    flex-shrink: 0;
    touch-action: none;
  }
  /* A thin visible line inside a wider grab area. */
  .resizer::after {
    content: '';
    position: absolute;
    background: transparent;
    transition: background var(--ease);
  }
  .resizer.x {
    width: 7px;
    margin: 0 -3px;
    cursor: col-resize;
  }
  .resizer.x::after {
    top: 0;
    bottom: 0;
    left: 3px;
    width: 1px;
  }
  .resizer.y {
    height: 7px;
    margin: -3px 0;
    cursor: row-resize;
  }
  .resizer.y::after {
    left: 0;
    right: 0;
    top: 3px;
    height: 1px;
  }
  .resizer:hover::after,
  .resizer.active::after {
    background: var(--accent);
  }
  .resizer:focus-visible {
    outline: none;
  }
  .resizer:focus-visible::after {
    background: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
  }
</style>
