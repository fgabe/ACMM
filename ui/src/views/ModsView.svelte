<script lang="ts">
  import { open } from '@tauri-apps/plugin-dialog';
  import { api, CATEGORIES, humanSize, PERF_SOURCE_MODS, type Conflict, type ModDetails, type ModMeta } from '../lib/api';
  import * as act from '../lib/actions';
  import Icon from '../lib/Icon.svelte';
  import ApplyBar from '../components/ApplyBar.svelte';
  import Lightbox from '../components/Lightbox.svelte';
  import Resizer from '../components/Resizer.svelte';
  import { LAYOUT_DEFAULTS, store } from '../lib/store.svelte';

  let filter = $state('');
  let detailTab = $state<'info' | 'options' | 'files'>('info');
  let details = $state<ModDetails | null>(null);
  let preview = $state<string | null>(null);
  let lightboxOpen = $state(false);
  let editing = $state<ModMeta | null>(null);
  let rows: HTMLTableRowElement[] = $state([]);
  let drag = $state<{ id: string; from: number; to: number } | null>(null);
  // A press on a row that becomes a drag once the pointer moves; until then it's a click.
  let press: { id: string; from: number; x: number; y: number } | null = null;
  const DRAG_THRESHOLD = 5;

  const snap = $derived(store.snap);
  const visible = $derived(
    store.mods.map((m, i) => ({ m, i })).filter(({ m }) => !filter || m.name.toLowerCase().includes(filter.toLowerCase())),
  );
  const sel = $derived(store.selected);
  // Options only matter with two or more to pick from (or combine).
  const tabs = $derived(
    (
      [
        ['info', 'Info'],
        ['options', 'Options'],
        ['files', 'Files'],
      ] as const
    ).filter(([id]) => id !== 'options' || (sel?.options.length ?? 0) > 1),
  );
  $effect(() => {
    if (detailTab === 'options' && (sel?.options.length ?? 0) < 2) detailTab = 'info';
  });

  // Load details and the preview whenever the selection (or the mod) changes.
  $effect(() => {
    const id = store.selectedId;
    void sel?.has_preview;
    void sel?.assets;
    editing = null;
    details = null;
    preview = null;
    if (!id) return;
    api.getModDetails(id).then((d) => store.selectedId === id && (details = d)).catch(() => {});
    api.getPreview(id).then((p) => store.selectedId === id && (preview = p)).catch(() => {});
  });

  let conflicts = $state<Conflict[]>([]);
  $effect(() => {
    void store.snap;
    api.getConflicts().then((c) => (conflicts = c)).catch(() => (conflicts = []));
  });

  /** Mods that share files with the selected one, and how many. The higher mod wins, so
      `over` mods sit above it in the list and the others below. */
  const related = $derived.by(() => {
    const out = new Map<string, { over: boolean; files: number }>();
    if (!sel) return out;
    for (const c of conflicts) {
      if (c.kind !== 'asset' && c.kind !== 'file') continue; // The rest is merged, nobody loses.
      const [winner, ...losers] = c.mods;
      const others = winner === sel.id ? losers : losers.includes(sel.id) ? [winner] : [];
      for (const id of others) out.set(id, { over: id === winner, files: (out.get(id)?.files ?? 0) + 1 });
    }
    return out;
  });
  const selPos = $derived(store.mods.findIndex((m) => m.id === store.selectedId));
  const relPos = $derived(store.mods.flatMap((m, i) => (related.has(m.id) ? [i] : [])));
  /** The line runs from the highest mod that beats the selected one to the lowest it beats. */
  const span = $derived({ top: Math.min(selPos, ...relPos), bottom: Math.max(selPos, ...relPos) });
  const relatedMods = $derived(store.mods.flatMap((m) => (related.has(m.id) ? [{ m, ...related.get(m.id)! }] : [])));
  const nFiles = (n: number) => `${n} file${n === 1 ? '' : 's'}`;

  // Keep the selected row in view when it changes from the keyboard.
  $effect(() => {
    const k = visible.findIndex(({ m }) => m.id === store.selectedId);
    rows[k]?.scrollIntoView({ block: 'nearest' });
    if (document.activeElement?.matches('tbody .name')) rows[k]?.querySelector<HTMLElement>('.name')?.focus();
  });

  function toggle(id: string, enabled: boolean) {
    store.run(() => api.setEnabled(id, enabled));
  }

  function move(id: string, to: number) {
    store.run(() => api.moveMod(id, Math.max(0, to)));
  }

  function startDrag(e: PointerEvent, id: string, from: number) {
    if (filter) return; // Reordering a filtered list would be confusing.
    e.preventDefault();
    store.selectedId = id;
    drag = { id, from, to: from };
  }

  function onRowPointerDown(e: PointerEvent, id: string, from: number) {
    // Primary button only, and not on the row's own controls.
    if (e.button !== 0 || filter || (e.target as HTMLElement).closest('button:not(.name), input, a')) return;
    press = { id, from, x: e.clientX, y: e.clientY };
  }

  function onPointerMove(e: PointerEvent) {
    if (press && !drag && Math.hypot(e.clientX - press.x, e.clientY - press.y) > DRAG_THRESHOLD) {
      window.getSelection()?.removeAllRanges();
      store.selectedId = press.id;
      drag = { id: press.id, from: press.from, to: press.from };
    }
    if (!drag) return;
    let to = rows.length;
    for (let i = 0; i < rows.length; i++) {
      const r = rows[i]?.getBoundingClientRect();
      if (r && e.clientY < r.top + r.height / 2) {
        to = i;
        break;
      }
    }
    drag.to = to;
  }

  function onPointerUp() {
    press = null;
    if (!drag) return;
    const { id, from, to } = drag;
    drag = null;
    if (to !== from && to !== from + 1) move(id, to > from ? to - 1 : to);
  }

  function onKey(e: KeyboardEvent) {
    // Keys belong to whatever has focus or is open on top; the list only gets the rest.
    const target = e.target as HTMLElement;
    if (e.defaultPrevented || store.view !== 'mods' || !sel || menu) return;
    if (target.closest('input, textarea, select, .menubar') || document.querySelector('dialog[open], [aria-modal="true"]')) return;
    if (e.key === ' ' && target.closest('button:not(.name), a')) return;
    const pos = store.mods.findIndex((m) => m.id === sel.id);
    if (e.altKey && e.key === 'ArrowUp') move(sel.id, pos - 1);
    else if (e.altKey && e.key === 'ArrowDown') move(sel.id, pos + 1);
    else if (e.key === 'ArrowUp' && pos > 0) store.selectedId = store.mods[pos - 1].id;
    else if (e.key === 'ArrowDown' && pos < store.mods.length - 1) store.selectedId = store.mods[pos + 1].id;
    else if (e.key === ' ') toggle(sel.id, !sel.enabled);
    else if (e.key === 'Delete') act.removeMod(sel.id);
    else return;
    e.preventDefault();
  }

  async function saveEdit() {
    if (!sel || !editing) return;
    const meta = editing;
    await store.run(() => api.updateMeta(sel.id, meta), 'Saved');
    editing = null;
  }

  const isGb = $derived(sel?.gb_id != null);
  /** DLC packs a mod needs that the user's game files don't include (only known when read from .xci/.nsp). */
  function missingDlc(m: (typeof store.mods)[number]): number[] {
    const have = store.snap?.settings.game_source?.dlc_packs;
    return have ? m.dlc.filter((d) => !have.includes(d)) : [];
  }
  let menu = $state<{ x: number; y: number; id: string } | null>(null);
  let menuEl: HTMLDivElement | undefined = $state();
  // Keep the whole menu inside the window; its height depends on the mod.
  $effect(() => {
    if (!menu || !menuEl) return;
    menu.x = Math.max(0, Math.min(menu.x, window.innerWidth - menuEl.offsetWidth - 8));
    menu.y = Math.max(0, Math.min(menu.y, window.innerHeight - menuEl.offsetHeight - 8));
  });

  function startEdit() {
    if (sel) editing = { name: sel.name, version: sel.version, author: sel.author, category: sel.category, url: sel.url, description: sel.description };
  }

  function openOnGameBanana(gbId: number) {
    store.browseFocus = gbId;
    store.view = 'browse';
  }

  function openMenu(e: MouseEvent, id: string) {
    e.preventDefault();
    store.selectedId = id;
    menu = { x: e.clientX, y: e.clientY, id };
  }

  // Run the action before closing: its `m` is a {@const} derived from `menu`, so it
  // can't be read once the menu is gone.
  function menuAction(fn: () => void) {
    try {
      fn();
    } finally {
      menu = null;
    }
  }

  async function removeOption(index: number, label: string) {
    if (!sel) return;
    const id = sel.id;
    if (await store.confirm('Remove option?', `"${label}" will be deleted from this mod.`, 'Remove', true)) {
      await store.run(() => api.removeOption(id, index));
    }
  }

  async function setPartsMode(parts: boolean) {
    if (sel && sel.parts !== parts) await store.run(() => api.setPartsMode(sel!.id, parts));
  }

  const partsOn = (m: { parts_on: boolean[] }) => m.parts_on.filter(Boolean).length;

  async function addOptionFromFile(id: string) {
    const picked = await open({ title: 'Add an option from an archive', filters: [{ name: 'Mod archives', extensions: ['zip', '7z'] }] });
    if (picked) store.queueInstall(picked, id);
  }

  async function setImage() {
    if (!sel) return;
    const id = sel.id;
    const img = await open({ title: 'Choose a preview image', filters: [{ name: 'Images', extensions: ['png', 'jpg', 'jpeg', 'webp'] }] });
    if (img) await store.run(() => api.setPreviewImage(id, img));
  }

  function status(m: (typeof store.mods)[number]) {
    if (!m.enabled) return { text: 'Off', cls: '' };
    if (m.unknown > 0) return { text: `${m.unknown} not in game`, cls: 'bad' };
    const rel = related.get(m.id);
    if (rel) return rel.over ? { text: `Wins ${nFiles(rel.files)}`, cls: 'over' } : { text: `Loses ${nFiles(rel.files)}`, cls: 'under' };
    return { text: [m.wins && `wins ${m.wins}`, m.loses && `loses ${m.loses}`].filter(Boolean).join(', ').replace(/^./, (c) => c.toUpperCase()), cls: '' };
  }
</script>

<svelte:window
  onpointermove={onPointerMove}
  onpointerup={onPointerUp}
  onkeydown={(e) => (e.key === 'Escape' && menu ? (menu = null) : onKey(e))}
  onclick={() => (menu = null)}
  onblur={() => (menu = null)}
/>

{#if menu}
  {@const m = store.mods.find((x) => x.id === menu!.id)}
  {@const pos = store.mods.findIndex((x) => x.id === menu!.id)}
  {#if m}
    <div class="ctx" role="menu" bind:this={menuEl} style:left="{menu.x}px" style:top="{menu.y}px">
      <button role="menuitem" onclick={() => menuAction(() => toggle(m.id, !m.enabled))}>{m.enabled ? 'Disable' : 'Enable'}</button>
      <div class="sep"></div>
      <button role="menuitem" disabled={pos === 0} onclick={() => menuAction(() => move(m.id, 0))}>Move to top</button>
      <button role="menuitem" disabled={pos === 0} onclick={() => menuAction(() => move(m.id, pos - 1))}>Move up<span class="kbd">Alt+↑</span></button>
      <button role="menuitem" disabled={pos === store.mods.length - 1} onclick={() => menuAction(() => move(m.id, pos + 1))}>Move down<span class="kbd">Alt+↓</span></button>
      <button role="menuitem" disabled={pos === store.mods.length - 1} onclick={() => menuAction(() => move(m.id, store.mods.length))}>Move to bottom</button>
      <div class="sep"></div>
      {#if m.gb_id != null}
        <button role="menuitem" onclick={() => menuAction(() => openOnGameBanana(m.gb_id!))}>GameBanana page</button>
      {/if}
      <button role="menuitem" onclick={() => menuAction(() => api.getModDetails(m.id).then((d) => act.openFolder(d.dir)))}>Open folder</button>
      <button role="menuitem" disabled={!m.assets} onclick={() => menuAction(() => act.extractOriginals(m.id))}>Extract original assets…</button>
      {#if m.gb_id == null}
        <button role="menuitem" onclick={() => menuAction(() => addOptionFromFile(m.id))}>Add option from file…</button>
      {/if}
      <button role="menuitem" onclick={() => menuAction(() => (store.packageId = m.id))}>Package for sharing…</button>
      <button role="menuitem" class="danger" onclick={() => menuAction(() => act.removeMod(m.id))}>Uninstall<span class="kbd">Del</span></button>
    </div>
  {/if}
{/if}

<div class="toolbar">
  <label for="profile" class="muted small">Profile</label>
  <select id="profile" class="field" value={snap?.settings.current_profile} onchange={(e) => store.run(() => api.profileSelect(e.currentTarget.value))}>
    {#each snap?.profiles ?? [] as p (p)}<option value={p}>{p}</option>{/each}
  </select>
  <label for="filter" class="sr-only">Filter mods</label>
  <div class="search">
    <Icon name="search" size={15} />
    <input id="filter" placeholder="Filter mods" bind:value={filter} />
  </div>
  <button class="btn" onclick={act.installArchives}><Icon name="plus" size={16} />Install…</button>
  <button class="btn" onclick={act.installFolder}><Icon name="folder" size={16} />Folder…</button>

  <ApplyBar />
</div>

<div class="split">
  <section class="list" aria-label="Load order">
    {#if store.mods.length === 0}
      <div class="empty">
        <h2>No mods yet</h2>
        <p>Drop a .zip, .7z or mod folder onto this window, or use <strong>Install…</strong>. Mods already in your emulator can be imported from <strong>File → Import mods from a folder</strong>.</p>
        <div class="row-btns">
          <button class="btn primary" onclick={act.installArchives}><Icon name="plus" size={16} />Install mod</button>
          <button class="btn" onclick={() => act.importFolder()}>Import folder…</button>
        </div>
      </div>
    {:else if visible.length === 0}
      <div class="empty"><h2>No match</h2><p>No installed mod matches “{filter}”.</p></div>
    {:else}
      <table class:reordering={!!drag}>
        <thead>
          <tr>
            <th class="c-grip"><span class="sr-only">Drag</span></th>
            <th class="c-on">On</th>
            <th class="c-pos" title="0 wins every conflict; new mods go to the bottom">Priority</th>
            <th>Name</th>
            <th class="c-status">Shared files</th>
            <th class="c-cat">Category</th>
          </tr>
        </thead>
        <tbody>
          {#each visible as { m, i }, k (m.id)}
            {@const st = status(m)}
            <tr
              bind:this={rows[k]}
              class:selected={store.selectedId === m.id}
              class:off={!m.enabled}
              class:related={related.has(m.id)}
              class:drop-before={drag && drag.to === k && drag.from !== k && drag.from !== k - 1}
              class:drop-after={drag && drag.to === visible.length && k === visible.length - 1 && drag.from !== k}
              class:dragging={drag?.id === m.id}
              onclick={() => (store.selectedId = m.id)}
              onpointerdown={(e) => onRowPointerDown(e, m.id, k)}
              oncontextmenu={(e) => openMenu(e, m.id)}
            >
              <td class="c-grip">
                <span class="grip" class:disabled={!!filter} onpointerdown={(e) => startDrag(e, m.id, k)} role="presentation" title="Drag a row to reorder (or Alt+↑/↓)">
                  <svg width="10" height="16" viewBox="0 0 10 16" aria-hidden="true"><circle cx="2.5" cy="3" r="1.4" /><circle cx="7.5" cy="3" r="1.4" /><circle cx="2.5" cy="8" r="1.4" /><circle cx="7.5" cy="8" r="1.4" /><circle cx="2.5" cy="13" r="1.4" /><circle cx="7.5" cy="13" r="1.4" /></svg>
                </span>
              </td>
              <td class="c-on">
                <button
                  class="check"
                  class:on={m.enabled}
                  aria-pressed={m.enabled}
                  aria-label="{m.enabled ? 'Disable' : 'Enable'} {m.name}"
                  onclick={(e) => {
                    e.stopPropagation();
                    toggle(m.id, !m.enabled);
                  }}>{#if m.enabled}<Icon name="check" size={12} stroke={3.4} />{/if}</button
                >
              </td>
              <td class="c-pos">
                {i}
                <!-- The conflict line: up to what beats the selected mod, down to what it beats. -->
                {#if i >= span.top && i <= selPos && span.top < selPos}<span class="line over" class:from={i === span.top} class:to={i === selPos}></span>{/if}
                {#if i >= selPos && i <= span.bottom && span.bottom > selPos}<span class="line under" class:from={i === selPos} class:to={i === span.bottom}></span>{/if}
                {#if related.has(m.id)}<span class="node {related.get(m.id)?.over ? 'over' : 'under'}"></span>{:else if i === selPos && related.size}<span class="node self"></span>{/if}
              </td>
              <td class="c-name"><div class="name-cell"><button class="truncate name" tabindex={store.selectedId === m.id ? 0 : -1} aria-current={store.selectedId === m.id ? 'true' : undefined} onclick={() => (store.selectedId = m.id)}>{m.name}</button>{#if m.update}<span class="badge-upd" title="A newer version is on GameBanana">Update</span>{/if}{#if m.dlc.length}<span class="badge-opt" class:badge-warn={missingDlc(m).length > 0} title={missingDlc(m).length ? `Needs DLC pack ${missingDlc(m).join(', ')}, which isn't in your game files` : `Changes DLC pack ${m.dlc.join(', ')} assets`}>DLC</span>{/if}{#if m.options.length > 1 && m.parts}<span class="badge-opt" title={m.options.filter((_, i) => m.parts_on[i]).join(', ')}>{partsOn(m)}/{m.options.length} parts</span>{:else if m.options.length > 1}<span class="badge-opt" title="{m.options.length} options; {m.options[m.active_option]} is active">{m.options[m.active_option]}</span>{/if}{#if m.warnings.length}<span class="warn-ico" title={m.warnings.join('\n')}><Icon name="warn" size={14} /></span>{/if}</div></td>
              <td class="c-status {st.cls}">
                {#if m.enabled && (m.wins || m.loses)}
                  <button
                    class="status-btn"
                    title="Show every shared file"
                    onclick={(e) => {
                      e.stopPropagation();
                      store.conflictsOpen = true;
                    }}>{st.text}</button
                  >
                {:else}{st.text}{/if}
              </td>
              <td class="c-cat soft truncate">{m.category}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  </section>

  <Resizer bind:size={store.layout.details} axis="x" reverse min={260} max={() => window.innerWidth * (window.innerWidth > 1050 ? 0.6 : 0.36)} initial={LAYOUT_DEFAULTS.details} label="Resize the details pane" />
  <aside class="details" aria-label="Mod details" style:flex-basis="{store.layout.details}px">
    {#if !sel}
      <div class="empty"><p>Select a mod to see its details.</p></div>
    {:else}
      <div class="tabs" role="tablist">
        {#each tabs as [id, label] (id)}
          <button role="tab" aria-selected={detailTab === id} class:active={detailTab === id} onclick={() => (detailTab = id as typeof detailTab)}>{label}</button>
        {/each}
      </div>
      <div class="pane">
        {#if detailTab === 'info'}
          {#if editing}
            <div class="form">
              <label for="e-name">Name</label><input id="e-name" class="field" bind:value={editing.name} />
              <label for="e-ver">Version</label><input id="e-ver" class="field" bind:value={editing.version} />
              <label for="e-auth">Author</label><input id="e-auth" class="field" bind:value={editing.author} />
              <label for="e-cat">Category</label><input id="e-cat" class="field" list="cat-list" bind:value={editing.category} />
              <label for="e-url">Link</label><input id="e-url" class="field" bind:value={editing.url} />
            </div>
            <label for="e-desc" class="eyebrow">Description</label>
            <textarea id="e-desc" class="field" rows="6" bind:value={editing.description}></textarea>
            <div class="row-btns">
              <button class="btn" onclick={() => (editing = null)}>Cancel</button>
              <button class="btn primary" disabled={!editing.name.trim()} onclick={saveEdit}>Save</button>
            </div>
          {:else}
            <div class="title-row">
              <h2>{sel.name}</h2>
              {#if !isGb}
                <button class="btn icon ghost" aria-label="Edit info" title="Edit info" onclick={startEdit}><Icon name="edit" size={15} /></button>
              {/if}
            </div>
            <p class="byline">{[sel.version && `Version ${sel.version}`, sel.author && `by ${sel.author}`].filter(Boolean).join(' ') || 'No version or author set'}</p>
            {#if preview && isGb}
              <img class="preview" src={preview} alt="Preview for {sel.name}" title="Double-click to enlarge" ondblclick={() => (lightboxOpen = true)} />
            {:else if preview}
              <button class="preview-btn" onclick={setImage} title="Click to change, double-click to enlarge">
                <img class="preview" src={preview} alt="Preview for {sel.name}" ondblclick={(e) => { e.stopPropagation(); lightboxOpen = true; }} />
                <span class="overlay"><Icon name="image" size={16} />Change image</span>
              </button>
            {:else if !isGb}
              <button class="preview placeholder" onclick={setImage}><Icon name="image" size={22} />Add a preview image</button>
            {/if}
            {#if relatedMods.length}
              <div class="rel">
                <h3>Shares files with</h3>
                <ul>
                  {#each relatedMods as { m, over, files } (m.id)}
                    <li>
                      <button class="truncate rel-name" onclick={() => (store.selectedId = m.id)}>{m.name}</button>
                      <span class={over ? 'over' : 'under'}>{over ? 'wins' : 'loses'} {nFiles(files)}</span>
                    </li>
                  {/each}
                </ul>
                <p class="muted small-text">The mod higher in the list wins. Drag to change it.</p>
              </div>
            {/if}
            <dl>
              <dt><label for="cat-select">Category</label></dt>
              <dd>
                <select id="cat-select" class="cat-select" value={sel.category} onchange={(e) => store.run(() => api.setCategory(sel.id, e.currentTarget.value))}>
                  {#each CATEGORIES.includes(sel.category) || !sel.category ? CATEGORIES : [sel.category, ...CATEGORIES] as c (c)}<option value={c}>{c}</option>{/each}
                </select>
              </dd>
              <dt>Size</dt><dd>{humanSize(sel.size)}</dd>
              <dt>Assets</dt><dd>{sel.assets}</dd>
              {#if sel.dlc.length}<dt>Needs</dt><dd>DLC pack {sel.dlc.join(', ')}</dd>{/if}
              {#if isGb}<dt>Source</dt><dd>GameBanana</dd>{:else if sel.url}<dt>Link</dt><dd><a href={sel.url} onclick={(e) => { e.preventDefault(); act.openLink(sel.url); }}>Mod page</a></dd>{/if}
            </dl>
            {#if details && Object.keys(details.patches).length}
              <div>
                <h3>Patches</h3>
                {#each Object.entries(details.patches) as [rdb, n] (rdb)}<div class="soft">{rdb} · {n} asset{n === 1 ? '' : 's'}</div>{/each}
              </div>
            {/if}
            {#if missingDlc(sel).length}
              <div class="notice warn">
                This mod changes assets from <strong>DLC pack {missingDlc(sel).join(', ')}</strong>, which isn't in your game files. It still merges, but those changes only show up in-game if you own and install that DLC.
              </div>
            {/if}
            {#if details?.unknown.length}
              <div class="notice bad">
                <strong>{details.unknown.length} asset(s) aren't part of your game version</strong> and will be skipped. The mod was probably made for another version of the game.
                <div class="mono">{details.unknown.slice(0, 12).join(', ')}{details.unknown.length > 12 ? ', …' : ''}</div>
              </div>
            {/if}
            {#if sel.warnings.length}
              <div class="notice warn">{#each sel.warnings as w, i (i)}<div>{w}</div>{/each}</div>
            {/if}
            {#if sel.gb_id !== null && PERF_SOURCE_MODS.includes(sel.gb_id)}
              <div class="notice warn">
                The <strong>Performance panel</strong> now covers this mod: it downloads the same patches when needed and lets you pick FPS, resolution and quality. You can uninstall this copy.
                <button class="btn" onclick={() => (store.view = 'performance')}>Open Performance panel</button>
              </div>
            {/if}
            {#if sel.description}<p class="desc">{sel.description}</p>{/if}
          {/if}
        {:else if detailTab === 'options'}
          <div class="seg" role="radiogroup" aria-label="How the options of {sel.name} work">
            <button role="radio" aria-checked={!sel.parts} class:on={!sel.parts} onclick={() => setPartsMode(false)}>Pick one</button>
            <button role="radio" aria-checked={sel.parts} class:on={sel.parts} onclick={() => setPartsMode(true)}>Use together</button>
          </div>
          <p class="muted small-text">
            {sel.parts
              ? 'Parts that change different things (like an outfit and a weapon): every ticked part is merged.'
              : 'Versions of the same thing (like 720p / 1080p): only the selected one is merged.'}
            Changes mark the profile as changed; Apply to use them.
          </p>
          <div class="opt-list" role={sel.parts ? 'group' : 'radiogroup'} aria-label="Options of {sel.name}">
            {#each sel.options as label, i (i)}
              {@const on = sel.parts ? sel.parts_on[i] : sel.active_option === i}
              <div class="opt" class:on>
                {#if sel.parts}
                  <button role="checkbox" aria-checked={on} class="opt-pick" disabled={on && partsOn(sel) === 1} title={on && partsOn(sel) === 1 ? 'One part stays on; turn the whole mod off instead' : ''} onclick={() => store.run(() => api.setPart(sel.id, i, !on))}>
                    <span class="box" aria-hidden="true">{#if on}<Icon name="check" size={12} stroke={3} />{/if}</span>
                    <span class="truncate">{label}</span>
                  </button>
                {:else}
                  <button role="radio" aria-checked={on} class="opt-pick" onclick={() => store.run(() => api.setOption(sel.id, i))}>
                    <span class="radio" aria-hidden="true"><span></span></span>
                    <span class="truncate">{label}</span>
                  </button>
                {/if}
                <button class="btn icon ghost" aria-label="Remove option {label}" title="Remove this option" disabled={sel.options.length < 2} onclick={() => removeOption(i, label)}><Icon name="trash" size={14} /></button>
              </div>
            {/each}
          </div>
          {#if isGb}
            <button class="btn" onclick={() => openOnGameBanana(sel.gb_id!)}><Icon name="browse" size={15} />{sel.parts ? 'More on GameBanana' : 'Get variants on GameBanana'}</button>
          {:else}
            <button class="btn" onclick={() => addOptionFromFile(sel.id)}><Icon name="plus" size={15} />Add option from file…</button>
          {/if}
        {:else}
          {#if !details}
            <div class="state"><span class="spinner"></span>Loading…</div>
          {:else if details.files.length === 0}
            <p class="muted">This mod has no files.</p>
          {:else}
            <ul class="files mono">
              {#each details.files.slice(0, 500) as f (f)}
                <li class="truncate" title={f}>{f}{#if f.endsWith('.rdb')}<span class="muted"> · rebuilt, not copied</span>{/if}</li>
              {/each}
            </ul>
          {/if}
        {/if}
        <div class="spacer"></div>
        {#if !editing}
          <div class="actions">
            {#if isGb}
              <button class="btn" onclick={() => openOnGameBanana(sel.gb_id!)}><Icon name="browse" size={15} />{sel.update ? 'Get update' : 'GameBanana page'}</button>
            {:else}
              <button class="btn" onclick={() => act.openFolder(details?.dir)}><Icon name="folder" size={15} />Open folder</button>
            {/if}
            <button class="btn danger" onclick={() => act.removeMod(sel.id)}><Icon name="trash" size={15} />Uninstall</button>
          </div>
        {/if}
      </div>
    {/if}
  </aside>
</div>

{#if lightboxOpen && preview && sel}
  <Lightbox images={[preview]} alt={sel.name} onclose={() => (lightboxOpen = false)} />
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
    width: 200px;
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
  thead th {
    position: sticky;
    top: 0;
    z-index: 1;
    padding: 8px 6px;
    background: var(--bg);
    border-bottom: 1px solid var(--line);
    text-align: left;
    font-size: 13px;
    font-weight: 500;
    color: var(--muted);
  }
  td {
    height: var(--row-h);
    padding: 0 6px;
    transition: background var(--ease);
  }
  tbody tr {
    cursor: default;
    /* Rows are dragged to reorder; don't select their text while doing it. */
    user-select: none;
  }
  table.reordering,
  table.reordering * {
    cursor: grabbing;
  }
  tbody tr:hover td {
    background: var(--hover);
  }
  tbody tr.selected td {
    background: var(--accent-soft);
  }
  tbody tr.selected .name {
    font-weight: 700;
  }
  tbody tr.selected .c-pos,
  tbody tr.related .c-pos {
    color: var(--text);
    font-weight: 600;
  }
  tbody tr.off .name,
  tbody tr.off td {
    color: var(--muted);
    font-weight: 400;
  }
  tbody tr.dragging td {
    opacity: 0.4;
  }
  tbody tr.drop-before td {
    box-shadow: inset 0 2px 0 var(--accent);
  }
  tbody tr.drop-after td {
    box-shadow: inset 0 -2px 0 var(--accent);
  }
  .c-grip {
    width: 30px;
    padding-left: var(--space-3);
  }
  .c-on {
    width: 40px;
  }
  .c-pos {
    position: relative;
    width: 84px;
    font-variant-numeric: tabular-nums;
    color: var(--muted);
  }
  .line,
  .node {
    position: absolute;
    right: 14px;
    pointer-events: none;
  }
  .line {
    top: 0;
    bottom: 0;
    width: 2px;
    background: currentColor;
  }
  .line.from {
    top: 50%;
  }
  .line.to {
    bottom: 50%;
  }
  .node {
    top: 50%;
    width: 10px;
    height: 10px;
    margin: -5px -4px 0 0;
    border-radius: 50%;
    background: currentColor;
  }
  .node.self {
    background: var(--bg);
    border: 2px solid var(--text);
    color: var(--text);
  }
  .over {
    color: var(--warn);
  }
  .under {
    color: var(--ok);
  }
  .c-cat {
    width: 130px;
  }
  .c-status {
    width: 130px;
  }
  td.c-status {
    font-size: 13px;
    font-weight: 500;
    color: var(--muted);
    white-space: nowrap;
  }
  td.c-status.over {
    color: var(--warn);
  }
  td.c-status.under {
    color: var(--ok);
  }
  td.c-status.bad {
    color: var(--danger);
  }
  .name-cell {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .name {
    padding: 2px 0;
    border: 0;
    background: transparent;
    font-weight: 500;
    text-align: left;
    cursor: inherit;
  }
  .soft {
    color: var(--text-soft);
  }
  .warn-ico {
    color: var(--warn);
  }
  .bad {
    color: var(--danger);
  }
  .grip {
    display: inline-flex;
    padding: 4px 2px;
    cursor: grab;
    fill: var(--muted);
    border-radius: var(--radius-sm);
    touch-action: none;
  }
  .grip:hover {
    fill: var(--text);
  }
  .grip.disabled {
    cursor: not-allowed;
    opacity: 0.4;
  }
  .check {
    width: 20px;
    height: 20px;
    padding: 0;
    border-radius: var(--radius-sm);
    border: 1px solid var(--muted);
    background: transparent;
    color: var(--accent);
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background var(--ease), border-color var(--ease);
  }
  .check.on {
    border-color: color-mix(in srgb, var(--accent) 55%, transparent);
  }
  .check:hover {
    border-color: var(--accent);
  }
  .details {
    flex: 0 0 340px;
    display: flex;
    flex-direction: column;
    background: var(--surface);
    min-width: 0;
  }
  .tabs {
    display: flex;
    padding: 0 var(--space-2);
    border-bottom: 1px solid var(--line);
  }
  .tabs button {
    min-height: 38px;
    padding: 0 14px;
    border: 0;
    background: transparent;
    color: var(--muted);
    font-weight: 600;
    cursor: pointer;
    transition: color var(--ease), box-shadow var(--ease);
  }
  .tabs button:hover {
    color: var(--text);
  }
  .tabs button.active {
    color: var(--text);
    box-shadow: inset 0 -2px 0 var(--accent);
  }
  .pane {
    flex: 1;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: 14px;
  }
  .preview {
    display: block;
    width: 100%;
    height: auto;
    max-height: 170px;
    object-fit: contain;
    background: var(--console);
    border-radius: var(--radius);
    flex-shrink: 0;
  }
  .preview.placeholder {
    height: 120px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    border: 1px dashed var(--line);
    background: transparent;
    color: var(--muted);
    cursor: pointer;
  }
  .preview.placeholder:hover {
    border-color: var(--accent);
    color: var(--text);
  }
  h2 {
    margin: 0;
    font-size: 20px;
    line-height: 1.2;
    word-break: break-word;
  }
  h3 {
    margin: 0 0 var(--space-1);
    font-size: 13px;
    font-weight: 600;
  }
  .byline {
    margin: -8px 0 0;
    font-size: 13px;
    color: var(--muted);
  }
  .rel ul {
    list-style: none;
    margin: 0 0 var(--space-1);
    padding: 0;
    font-size: 13px;
  }
  .rel li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    min-height: 28px;
  }
  .rel li span {
    white-space: nowrap;
  }
  .rel-name {
    padding: 2px 0;
    border: 0;
    background: transparent;
    text-align: left;
    cursor: pointer;
  }
  .rel-name:hover {
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  dl {
    margin: 0;
    display: grid;
    grid-template-columns: 80px minmax(0, 1fr);
    gap: 6px var(--space-3);
    font-size: 13px;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
  }
  .desc {
    margin: 0;
    line-height: 1.5;
    color: var(--text-soft);
    white-space: pre-line;
    user-select: text;
  }
  .notice {
    padding: 10px 12px;
    border-radius: var(--radius);
    font-size: 12.5px;
    line-height: 1.5;
  }
  .notice.bad {
    border: 1px solid var(--danger-line);
    color: var(--danger);
  }
  .notice.warn {
    border: 1px solid var(--warn-line);
    color: var(--warn);
  }
  .notice .mono {
    margin-top: 4px;
    word-break: break-all;
  }
  .form {
    display: grid;
    grid-template-columns: 70px minmax(0, 1fr);
    gap: var(--space-2) var(--space-3);
    align-items: center;
  }
  .form label {
    color: var(--muted);
  }
  .row-btns {
    display: flex;
    gap: var(--space-2);
    justify-content: flex-end;
  }
  .empty .row-btns {
    justify-content: center;
    margin-top: var(--space-2);
  }
  .status-btn {
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .status-btn:hover {
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .cat-select {
    margin: -3px 0 -3px -6px;
    padding: 2px 4px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    cursor: pointer;
    max-width: 100%;
  }
  .cat-select:hover {
    border-color: var(--line);
    background: var(--field);
  }
  .badge-upd,
  .badge-opt {
    flex-shrink: 0;
    padding: 1px 6px;
    border-radius: var(--radius-sm);
    font-size: 11px;
    font-weight: 600;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .badge-opt {
    background: var(--field);
    color: var(--text-soft);
    max-width: 140px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .badge-opt.badge-warn {
    color: var(--warn);
  }
  .small-text {
    margin: 0;
    font-size: 12.5px;
  }
  .opt-list {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .opt {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    padding-right: var(--space-1);
  }
  .opt + .opt {
    border-top: 1px solid var(--line);
  }
  .opt.on {
    background: var(--accent-soft);
  }
  .opt-pick {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 40px;
    padding: 0 var(--space-3);
    border: 0;
    background: transparent;
    text-align: left;
    cursor: pointer;
  }
  .radio {
    width: 16px;
    height: 16px;
    border-radius: 50%;
    border: 2px solid var(--muted);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }
  .opt.on .radio {
    border-color: var(--accent);
  }
  .box {
    width: 16px;
    height: 16px;
    border-radius: 4px;
    border: 2px solid var(--muted);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }
  .opt.on .box {
    border-color: var(--accent);
    background: var(--accent);
    color: var(--on-accent);
  }
  .opt-pick:disabled {
    cursor: default;
  }
  .opt-pick:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .opt.on .radio span {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent);
  }
  .files {
    list-style: none;
    margin: 0;
    padding: 0;
    line-height: 1.9;
    color: var(--text-soft);
  }
  .spacer {
    flex: 1;
  }
  .actions {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-2);
  }
  .title-row {
    display: flex;
    align-items: flex-start;
    gap: var(--space-2);
  }
  .title-row h2 {
    flex: 1;
    min-width: 0;
  }
  .preview-btn {
    position: relative;
    padding: 0;
    border: 0;
    background: transparent;
    cursor: pointer;
    border-radius: var(--radius);
    flex-shrink: 0;
  }
  .preview-btn .overlay {
    position: absolute;
    inset: auto 8px 8px auto;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    border-radius: var(--radius);
    background: rgba(0, 0, 0, 0.6);
    color: #fff;
    font-size: 12.5px;
    font-weight: 600;
    opacity: 0;
    transition: opacity var(--ease);
  }
  .preview-btn:hover .overlay,
  .preview-btn:focus-visible .overlay {
    opacity: 1;
  }
  .ctx {
    position: fixed;
    z-index: 40;
    min-width: 210px;
    padding: var(--space-1);
    background: var(--surface);
    border: 1px solid var(--line);
    border-radius: var(--radius);
    box-shadow: var(--shadow);
  }
  .ctx button {
    display: flex;
    align-items: center;
    width: 100%;
    min-height: 30px;
    padding: 0 var(--space-3);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    text-align: left;
    cursor: pointer;
  }
  .ctx button:hover:not(:disabled) {
    background: var(--accent-soft);
  }
  .ctx button:disabled {
    color: var(--muted);
    cursor: default;
  }
  .ctx button.danger {
    color: var(--danger);
  }
  .ctx .sep {
    height: 1px;
    margin: var(--space-1) 0;
    background: var(--line);
  }
  .kbd {
    margin-left: auto;
    font-size: 11.5px;
    color: var(--muted);
  }
  @media (max-width: 1050px) {
    .c-cat {
      display: none;
    }
    .details {
      max-width: 36vw;
    }
  }
</style>
