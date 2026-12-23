<script lang="ts" module>
  import { api } from '../lib/api';

  // Previews are full-size screenshots; strips only need small copies, made once per image.
  const THUMB_WIDTH = 800;
  const thumbs = new Map<string, string>();
  let queue: Promise<unknown> = Promise.resolve();

  async function shrink(url: string): Promise<string> {
    const img = new Image();
    img.src = url;
    await img.decode();
    const scale = Math.min(1, THUMB_WIDTH / img.naturalWidth);
    const canvas = document.createElement('canvas');
    canvas.width = Math.round(img.naturalWidth * scale);
    canvas.height = Math.round(img.naturalHeight * scale);
    canvas.getContext('2d')!.drawImage(img, 0, 0, canvas.width, canvas.height);
    return canvas.toDataURL('image/jpeg', 0.85);
  }

  /** One at a time, so a long list doesn't read every image at once. */
  function loadThumb(key: string, id: string): Promise<string | null> {
    const job = queue.then(async () => {
      if (!thumbs.has(key)) {
        const url = await api.getPreview(id);
        if (url) thumbs.set(key, await shrink(url));
      }
      return thumbs.get(key) ?? null;
    }).catch(() => null);
    queue = job;
    return job;
  }
</script>

<script lang="ts">
  // A mod's preview as a background, loaded once it scrolls into view.
  let { id, previewAt }: { id: string; previewAt: number | null } = $props();

  let el: HTMLDivElement;
  let url = $state<string | null>(null);

  $effect(() => {
    const key = `${id}:${previewAt}`;
    const cached = thumbs.get(key);
    url = cached ?? null;
    if (previewAt === null || cached) return;
    let live = true;
    const seen = new IntersectionObserver((entries) => {
      if (!entries.some((e) => e.isIntersecting)) return;
      seen.disconnect();
      loadThumb(key, id).then((u) => live && (url = u));
    }, { rootMargin: '200px' });
    seen.observe(el);
    return () => {
      live = false;
      seen.disconnect();
    };
  });
</script>

<div class="mod-art" bind:this={el} style:background-image={url ? `url("${url}")` : null}></div>

<style>
  .mod-art {
    position: absolute;
    inset: 0;
    background: var(--field) 50% 25% / cover no-repeat;
  }
</style>
