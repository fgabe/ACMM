<script lang="ts">
  import { api, compact, humanSize, PERF_SOURCE_MODS, shortDate, type GbFile, type GbPage, type GbRow, type GbSort } from '../lib/api';
  import * as act from '../lib/actions';
  import { sanitize } from '../lib/html';
  import Icon from '../lib/Icon.svelte';
  import Lightbox from '../components/Lightbox.svelte';
  import { store } from '../lib/store.svelte';

  const SORTS: [GbSort, string][] = [
    ['MostDownloaded', 'Most downloaded'],
    ['LatestUpdated', 'Recently updated'],
    ['Newest', 'Newest'],
    ['MostLiked', 'Most liked'],
    ['MostViewed', 'Most viewed'],
  ];

  let sort = $state<GbSort>('MostDownloaded');
  let search = $state('');
  let rows = $state<GbRow[] | null>(null);
  let listError = $state<string | null>(null);
  let selectedId = $state<number | null>(store.browseFocus);
  store.browseFocus = null;
  let page = $state<GbPage | null>(null);
  let pageError = $state<string | null>(null);
  let shot = $state(0);
  let lightboxOpen = $state(false);

  const baseRows = $derived(rows?.filter((r) => !(store.isRecomp && PERF_SOURCE_MODS.includes(r.id))) ?? null);
  const visible = $derived(
    baseRows?.filter((r) => !search || `${r.name} ${r.author}`.toLowerCase().includes(search.toLowerCase())) ?? []
  );
  const html = $derived(page ? sanitize(page.html) : '');
  const busy = $derived(store.installBusy > 0 || !!store.install);

  async function loadList() {
    listError = null;
    rows = null;
    try {
      rows = await api.gbList(sort);
      const first = rows.find((r) => !(store.isRecomp && PERF_SOURCE_MODS.includes(r.id)));
      if (selectedId === null && first) selectedId = first.id;
    } catch (e) {
      listError = String(e);
    }
  }

  async function loadPage(id: number) {
    pageError = null;
    page = null;
    shot = 0;
    try {
      const p = await api.gbPage(id);
      if (selectedId === id) page = p;
    } catch (e) {
      if (selectedId === id) pageError = String(e);
    }
  }

  $effect(() => {
    void sort;
    void store.gbVersion;
    loadList();
  });
  $effect(() => {
    void store.gbVersion;
    if (selectedId !== null) loadPage(selectedId);
  });

  /** What installing a file would do, given what's already in the library. */
  function fileAction(f: GbFile): { label: string; primary: boolean } {
    const inst = page?.installed ?? [];
    if (!inst.length) return { label: 'Install', primary: true };
    if (inst.some((m) => m.gb_files.includes(f.id))) return { label: 'Reinstall', primary: false };
    if (page?.update) return { label: 'Get update', primary: true };
    // Whether it's a variant or a separate part is worked out once it's downloaded.
    return { label: 'Install', primary: false };
  }

  function onDescriptionClick(e: MouseEvent) {
    const a = (e.target as HTMLElement).closest('a');
    if (!a) return;
    e.preventDefault();
    const href = a.getAttribute('data-href');
    if (href) act.openLink(href);
  }
</script>

<div class="toolbar">
  <h1>GameBanana</h1>
  <label for="gb-search" class="sr-only">Search Age of Calamity mods</label>
  <div class="search">
    <Icon name="search" size={15} />
    <input id="gb-search" placeholder="Search Age of Calamity mods" bind:value={search} />
  </div>
  <label for="gb-sort" class="muted small">Sort</label>
  <select id="gb-sort" class="field" bind:value={sort}>
    {#each SORTS as [id, label] (id)}<option value={id}>{label}</option>{/each}
  </select>
  <button class="btn icon" title="Refresh" aria-label="Refresh" onclick={loadList}><Icon name="refresh" size={16} /></button>
  <span class="count muted">{baseRows ? `${baseRows.length} mods` : ''}</span>
</div>

<div class="split">
  <section class="list" aria-label="Results">
    {#if listError}
      <div class="empty">
        <h2>Can't reach GameBanana</h2>
        <p>{listError}</p>
        <button class="btn" onclick={loadList}><Icon name="refresh" size={15} />Try again</button>
      </div>
    {:else if rows === null}
      <div class="empty"><span class="spinner"></span><p>Loading mods…</p></div>
    {:else if visible.length === 0}
      <div class="empty"><h2>No match</h2><p>No Age of Calamity mod matches “{search}”.</p></div>
    {:else}
      <table>
        <thead>
          <tr>
            <th class="c-thumb"><span class="sr-only">Preview</span></th>
            <th>Mod</th>
            <th class="c-date">Updated</th>
            <th class="c-likes">Likes</th>
            <th class="c-lib">Library</th>
          </tr>
        </thead>
        <tbody>
          {#each visible as r (r.id)}
            <tr class:selected={selectedId === r.id} onclick={() => (selectedId = r.id)}>
              <td class="c-thumb">
                {#if r.thumb}<img src={r.thumb} alt="" loading="lazy" />{:else}<span class="noimg"></span>{/if}
              </td>
              <td>
                <button class="name-btn" onclick={() => (selectedId = r.id)}>
                  <span class="truncate name">{r.name}</span>
                  <span class="truncate muted small">{r.author}</span>
                </button>
              </td>
              <td class="c-date soft">{shortDate(r.modified)}</td>
              <td class="c-likes soft mono">{compact(r.likes)}</td>
              <td class="c-lib">
                {#if PERF_SOURCE_MODS.includes(r.id)}<span class="tag perf">Performance</span>{:else if r.update}<span class="tag warn">Update</span>{:else if r.installed}<span class="tag ok">Installed</span>{:else}<span class="muted">—</span>{/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  </section>

  <aside class="page" aria-label="Mod page">
    {#if selectedId === null}
      <div class="empty"><p>Select a mod to see its page.</p></div>
    {:else if pageError}
      <div class="empty">
        <h2>Couldn't load this mod</h2>
        <p>{pageError}</p>
        <button class="btn" onclick={() => selectedId !== null && loadPage(selectedId)}>Try again</button>
      </div>
    {:else if !page}
      <div class="empty"><span class="spinner"></span></div>
    {:else}
      <div class="scroll">
        {#if page.images.length}
          <div class="gallery">
            <img
              src={page.images[shot].medium}
              alt="Screenshot {shot + 1} of {page.images.length} for {page.summary.name}"
              title="Double-click to view full size"
              ondblclick={() => (lightboxOpen = true)}
            />
            {#if page.images.length > 1}
              <button class="nav prev" aria-label="Previous screenshot" onclick={() => (shot = (shot - 1 + page!.images.length) % page!.images.length)}>‹</button>
              <button class="nav next" aria-label="Next screenshot" onclick={() => (shot = (shot + 1) % page!.images.length)}>›</button>
              <div class="dots" aria-hidden="true">
                {#each page.images as _, i (i)}<span class:on={i === shot}></span>{/each}
              </div>
            {/if}
          </div>
        {/if}

        <div>
          <h2>{page.summary.name}</h2>
          <div class="muted small byline">
            by {page.summary.author}
            · <a href={page.summary.url} onclick={(e) => { e.preventDefault(); act.openLink(page!.summary.url); }}>View on GameBanana <Icon name="external" size={12} /></a>
          </div>
        </div>

        <div class="stats">
          <span><strong>{compact(page.downloads)}</strong> downloads</span>
          <span><strong>{compact(page.summary.likes)}</strong> likes</span>
          <span>Updated <strong>{shortDate(page.summary.modified)}</strong></span>
          {#if page.summary.version}<span>v<strong>{page.summary.version}</strong></span>{/if}
        </div>

        {#if PERF_SOURCE_MODS.includes(page.summary.id)}
          <div class="notice perf">
            {#if store.isRecomp}
              This mod's FPS/graphics patches are handled natively by <strong>Cataclysm Era</strong> and are not needed in Recomp mode.
            {:else}
              This mod powers the <strong>Performance panel</strong>. There's nothing to install: the panel downloads the files it needs when you Apply, and picks up the author's updates automatically.
              <button class="btn primary" onclick={() => (store.view = 'performance')}><Icon name="performance" size={15} />Open Performance panel</button>
            {/if}
          </div>
        {:else if page.update}
          <div class="notice warn">An update is available. Installing a file below replaces the matching option in your library.</div>
        {:else if page.installed.length === 1}
          {@const m = page.installed[0]}
          <div class="notice ok">In your library as <strong>{m.name}</strong>{m.options.length > 1 ? ` with ${m.options.length} options` : ''}.</div>
        {:else if page.installed.length > 1}
          <div class="notice ok">In your library as {page.installed.length} mods: {#each page.installed as m, i (m.id)}{i ? ', ' : ''}<strong>{m.name}</strong>{/each}.</div>
        {/if}

        {#if PERF_SOURCE_MODS.includes(page.summary.id)}
          <!-- Files are handled by the Performance panel. -->
        {:else}
        <div class="eyebrow">Files</div>
        {#if page.files.length === 0}
          <p class="muted">This mod has no downloadable files on GameBanana. Open its page to get it.</p>
        {:else}
          <ul class="files">
            {#each page.files as f (f.id)}
              {@const a = fileAction(f)}
              <li>
                <div class="file-info">
                  <span class="mono truncate" title={f.name}>{f.name}</span>
                  <span class="muted small">{humanSize(f.size)} · {shortDate(f.added)}{f.description ? ` · ${f.description}` : ''}</span>
                </div>
                <button class="btn {a.primary ? 'primary' : ''}" disabled={busy} onclick={() => store.installFromGameBanana(page!.summary.id, f.id)}>{a.label}</button>
              </li>
            {/each}
          </ul>
          {#if page.files.length > 1}
            <p class="muted small">Files from one page install as one mod. Ones that change the same things (like 720p and 1080p) become options you pick between; ones that change different things become parts you can use together.</p>
          {/if}
        {/if}
        {/if}

        {#if store.download}
          <div class="download" role="status">
            <span class="truncate">Downloading {store.download.file}</span>
            <span class="bar"><span style:width="{Math.round((store.download.received / Math.max(store.download.total, 1)) * 100)}%"></span></span>
            <span class="mono small">{humanSize(store.download.received)} / {humanSize(store.download.total)}</span>
          </div>
        {/if}

        {#if html}
          <div class="eyebrow">Description</div>
          <!-- Sanitised in lib/html.ts: allow-listed tags only, no attributes except checked link targets. -->
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
          <div class="desc" onclick={onDescriptionClick}>{@html html}</div>
        {/if}
      </div>
    {/if}
  </aside>
</div>

{#if lightboxOpen && page?.images.length}
  <Lightbox
    images={page.images.map((i) => i.large || i.medium)}
    index={shot}
    alt={page.summary.name}
    onchange={(i) => (shot = i)}
    onclose={() => (lightboxOpen = false)}
  />
{/if}

<style>
  .toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-bottom: 1px solid var(--line);
    background: var(--surface);
  }
  h1 {
    margin: 0 var(--space-2) 0 0;
    font-family: var(--font-display);
    font-size: 20px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .small {
    font-size: 12px;
  }
  .search {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    padding: 0 10px;
    border-radius: var(--radius);
    border: 1px solid var(--line);
    background: var(--field);
    color: var(--muted);
    width: 260px;
  }
  .search input {
    border: 0;
    background: transparent;
    outline: none;
    width: 100%;
    color: var(--text);
  }
  .search:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .count {
    margin-left: auto;
    font-size: 12.5px;
  }
  .split {
    flex: 1;
    display: flex;
    min-height: 0;
  }
  .list {
    flex: 1;
    min-width: 0;
    overflow: auto;
    border-right: 1px solid var(--line);
  }
  table {
    width: 100%;
    border-collapse: collapse;
    table-layout: fixed;
  }
  th {
    position: sticky;
    top: 0;
    z-index: 1;
    padding: 8px 6px;
    background: var(--surface);
    border-bottom: 1px solid var(--line);
    text-align: left;
    font-size: 11.5px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
  }
  td {
    padding: 6px;
    border-top: 1px solid var(--line);
    transition: background var(--ease);
  }
  tbody tr:hover td {
    background: var(--hover);
  }
  tbody tr.selected td {
    background: var(--accent-soft);
  }
  tbody tr.selected td:nth-child(2) {
    box-shadow: inset 2px 0 0 var(--accent);
  }
  .c-thumb {
    width: 88px;
    padding-left: var(--space-3);
  }
  .c-thumb img,
  .noimg {
    display: block;
    width: 72px;
    height: 40px;
    object-fit: cover;
    border-radius: var(--radius-sm);
    background: var(--field);
  }
  .c-date {
    width: 110px;
  }
  .c-likes {
    width: 64px;
  }
  .c-lib {
    width: 110px;
  }
  .name-btn {
    display: flex;
    flex-direction: column;
    gap: 2px;
    width: 100%;
    min-width: 0;
    padding: 0;
    border: 0;
    background: transparent;
    text-align: left;
    cursor: pointer;
  }
  .name {
    font-weight: 600;
  }
  .soft {
    color: var(--text-soft);
  }
  .tag {
    padding: 2px 8px;
    border-radius: var(--radius-sm);
    font-size: 12px;
    font-weight: 600;
    border: 1px solid;
  }
  .tag.ok {
    color: var(--ok);
    border-color: color-mix(in srgb, var(--ok) 40%, transparent);
  }
  .tag.perf {
    color: var(--accent);
    border-color: var(--accent-line);
  }
  .tag.warn {
    color: var(--warn);
    border-color: var(--warn-line);
  }
  .page {
    flex: 0 0 380px;
    min-width: 0;
    display: flex;
    flex-direction: column;
    background: var(--surface);
  }
  .scroll {
    flex: 1;
    overflow: auto;
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  .gallery {
    position: relative;
    border-radius: var(--radius);
    overflow: hidden;
    background: var(--field);
    flex-shrink: 0;
  }
  .gallery img {
    display: block;
    width: 100%;
    height: auto;
    max-height: 360px;
    object-fit: contain;
    background: var(--console);
  }
  .nav {
    position: absolute;
    top: 50%;
    transform: translateY(-50%);
    width: 32px;
    height: 44px;
    border: 0;
    border-radius: var(--radius);
    background: rgba(0, 0, 0, 0.45);
    color: #fff;
    font-size: 22px;
    cursor: pointer;
  }
  .nav:hover {
    background: rgba(0, 0, 0, 0.65);
  }
  .prev {
    left: 6px;
  }
  .next {
    right: 6px;
  }
  .dots {
    position: absolute;
    bottom: 8px;
    left: 0;
    right: 0;
    display: flex;
    justify-content: center;
    gap: 5px;
  }
  .dots span {
    width: 7px;
    height: 4px;
    border-radius: 2px;
    background: rgba(255, 255, 255, 0.5);
  }
  .dots span.on {
    width: 16px;
    background: #fff;
  }
  h2 {
    margin: 0;
    font-family: var(--font-display);
    font-size: 24px;
    line-height: 1.15;
  }
  .byline a {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }
  .stats {
    display: flex;
    flex-wrap: wrap;
    gap: 6px var(--space-4);
    font-size: 13px;
    color: var(--muted);
  }
  .stats strong {
    color: var(--text);
  }
  .notice {
    padding: 10px 12px;
    border-radius: var(--radius);
    font-size: 13px;
    line-height: 1.45;
  }
  .notice.warn {
    border: 1px solid var(--warn-line);
    background: var(--warn-soft);
    color: var(--warn);
  }
  .notice.perf {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-2);
    border: 1px solid var(--accent-line);
    background: var(--accent-soft);
  }
  .notice.ok {
    border: 1px solid var(--line);
  }
  .files {
    list-style: none;
    margin: 0;
    padding: 0;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .files li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 6px 6px 10px;
  }
  .files li + li {
    border-top: 1px solid var(--line);
  }
  .file-info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .download {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
  }
  .bar {
    height: 6px;
    border-radius: 3px;
    background: var(--field);
    overflow: hidden;
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
    transition: width var(--ease);
  }
  .desc {
    line-height: 1.55;
    color: var(--text-soft);
    user-select: text;
    word-break: break-word;
  }
  .desc :global(a) {
    cursor: pointer;
    text-decoration: underline;
    color: var(--accent);
  }
  .desc :global(h1),
  .desc :global(h2),
  .desc :global(h3) {
    font-size: 15px;
    margin: 10px 0 4px;
    color: var(--text);
  }
  .desc :global(p) {
    margin: 0 0 8px;
  }
  .desc :global(ul),
  .desc :global(ol) {
    margin: 0 0 8px;
    padding-left: 20px;
  }
  @media (max-width: 1100px) {
    .c-likes,
    .c-date {
      display: none;
    }
    .page {
      flex-basis: 320px;
    }
  }
</style>
