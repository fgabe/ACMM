<script lang="ts">
  import { fade } from 'svelte/transition';
  import { prefersReducedMotion } from 'svelte/motion';
  import { open } from '@tauri-apps/plugin-dialog';
  import { api, CATEGORIES, humanSize, PERF_SOURCE_MODS, type Conflict, type ModDetails, type ModMeta, type ModRow } from '../lib/api';
  import * as act from '../lib/actions';
  import Icon from '../lib/Icon.svelte';
  import ApplyBar from '../components/ApplyBar.svelte';
  import emblem from '../assets/emblem.webp';
  import Lightbox from '../components/Lightbox.svelte';
  import ModArt from '../components/ModArt.svelte';
  import Resizer from '../components/Resizer.svelte';
  import { LAYOUT_DEFAULTS, store } from '../lib/store.svelte';

  let filter = $state('');
  let detailTab = $state<'info' | 'options' | 'conflicts' | 'files'>('info');
  let details = $state<ModDetails | null>(null);
  /** The selected mod's picture; the previous one stays until the next has loaded. */
  let shown = $state<{ key: string; url: string | null } | null>(null);
  /** The details pane in the showcase; the list always has it. */
  let paneOpen = $state(false);
  let lightboxOpen = $state(false);
  let editing = $state<ModMeta | null>(null);
  let rows: HTMLElement[] = $state([]);
  let drag = $state<{ id: string; from: number; to: number } | null>(null);
  // A press on a row that becomes a drag once the pointer moves; until then it's a click.
  let press: { id: string; from: number; x: number; y: number } | null = null;
  const DRAG_THRESHOLD = 5;

  const snap = $derived(store.snap);
  const visible = $derived(
    store.mods.map((m, i) => ({ m, i })).filter(({ m }) => {
      const q = filter.toLowerCase();
      return [m.name, ...(store.showcase ? [] : [m.id, m.gb_id ?? '', ...m.rdbs])].some((v) => String(v).toLowerCase().includes(q));
    }),
  );
  const sel = $derived(store.selected);
  // Options only matter with two or more to pick from (or combine).
  const tabs = $derived(
    (
      [
        ['info', 'Info'],
        ['options', 'Options'],
        ['conflicts', 'Conflicts'],
        ['files', 'Files'],
      ] as const
    ).filter(([id]) => id !== 'options' || (sel?.options.length ?? 0) > 1),
  );
  $effect(() => {
    if (detailTab === 'options' && (sel?.options.length ?? 0) < 2) detailTab = 'info';
  });

  $effect(() => {
    void store.selectedId;
    editing = null;
    details = null;
  });
  $effect(() => {
    void store.snap; // Files change with the options, and the index may just have finished loading.
    const id = store.selectedId;
    if (id) api.getModDetails(id).then((d) => store.selectedId === id && (details = d)).catch(() => {});
  });

  // A string, so other changes to the mod don't reload the picture.
  const previewKey = $derived(sel ? `${sel.id}:${sel.preview_at}` : '');
  $effect(() => {
    const key = previewKey;
    if (!key) {
      shown = null;
      return;
    }
    const show = (url: string | null) => previewKey === key && (shown = { key, url });
    api.getPreview(key.slice(0, key.lastIndexOf(':'))).then(show).catch(() => show(null));
  });
  const preview = $derived(shown?.key === previewKey ? shown.url : null);
  const artFade = $derived({ duration: prefersReducedMotion.current ? 0 : 180 });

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
  /** Every file the selected mod shares, for the Conflicts tab. Tables and patches are merged, so nobody loses those. */
  const shared = $derived(
    conflicts.flatMap((c) => {
      if (!sel || !c.mods.includes(sel.id)) return [];
      const result = c.kind !== 'asset' && c.kind !== 'file' ? 'merged' : c.mods[0] === sel.id ? 'wins' : 'loses';
      const others = c.mods.filter((id) => id !== sel.id).map((id) => store.mods.find((m) => m.id === id)?.name ?? id);
      return [{ kind: c.kind, key: c.key, result, others: others.join(', ') }];
    }),
  );
  /** What Apply works with: the enabled mods only. */
  const totals = $derived(
    store.mods.filter((m) => m.enabled).reduce((t, m) => ({ n: t.n + 1, assets: t.assets + m.assets, files: t.files + m.files, size: t.size + m.size, unknown: t.unknown + m.unknown }), { n: 0, assets: 0, files: 0, size: 0, unknown: 0 }),
  );
  const nFiles = (n: number) => `${n} file${n === 1 ? '' : 's'}`;

  // Keep the selected row in view when it changes from the keyboard.
  $effect(() => {
    const k = visible.findIndex(({ m }) => m.id === store.selectedId);
    rows[k]?.scrollIntoView({ block: 'nearest' });
    if (document.activeElement?.matches('.list .name')) rows[k]?.querySelector<HTMLElement>('.name')?.focus();
  });

  function openPane(tab: typeof detailTab) {
    paneOpen = !(paneOpen && detailTab === tab);
    detailTab = tab;
  }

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
    const at = visible.findIndex(({ m }) => m.id === sel.id); // The arrows skip what the search hides.
    if (e.altKey && e.key === 'ArrowUp') move(sel.id, pos - 1);
    else if (e.altKey && e.key === 'ArrowDown') move(sel.id, pos + 1);
    else if (e.key === 'ArrowUp' && at > 0) store.selectedId = visible[at - 1].m.id;
    else if (e.key === 'ArrowDown' && at < visible.length - 1) store.selectedId = visible[at + 1].m.id;
    else if (e.key === ' ') toggle(sel.id, !sel.enabled);
    else if (e.key === 'Delete') act.removeMod(sel.id);
    else return;
    e.preventDefault();
  }

  async function saveEdit() {
    if (!sel || !editing) return;
    const meta = editing;
    // Failed: keep what was typed.
    if ((await store.run(() => api.updateMeta(sel.id, meta), 'Saved')) !== undefined) editing = null;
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

{#snippet nameCell(m: ModRow)}
  <button class="truncate name" tabindex={store.selectedId === m.id ? 0 : -1} aria-current={store.selectedId === m.id ? 'true' : undefined} onclick={() => (store.selectedId = m.id)}>{m.name}</button>{#if m.update}<span class="badge-upd" title="A newer version is on GameBanana">Update</span>{/if}{#if m.dlc.length}<span class="badge-opt" class:badge-warn={missingDlc(m).length > 0} title={missingDlc(m).length ? `Needs DLC pack ${missingDlc(m).join(', ')}, which isn't in your game files` : `Changes DLC pack ${m.dlc.join(', ')} assets`}>DLC</span>{/if}{#if m.options.length > 1 && m.parts}<span class="badge-opt" title={m.options.filter((_, i) => m.parts_on[i]).join(', ')}>{partsOn(m)}/{m.options.length} parts</span>{:else if m.options.length > 1}<span class="badge-opt" title="{m.options.length} options; {m.options[m.active_option]} is active">{m.options[m.active_option]}</span>{/if}{#if m.warnings.length}<span class="warn-ico" title={m.warnings.join('\n')}><Icon name="warn" size={14} /></span>{/if}
{/snippet}

{#snippet onOff(m: ModRow)}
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
{/snippet}

{#snippet count(m: ModRow, n: number, cls: string)}
  {#if n && m.enabled}
    <button class="status-btn {cls}" title="Show these files" onclick={() => (detailTab = 'conflicts')}>{n}</button>
  {:else}-{/if}
{/snippet}

{#snippet modActions(sel: ModRow)}
  {#if isGb}
    <button class="btn" onclick={() => openOnGameBanana(sel.gb_id!)}><Icon name="browse" size={15} />{sel.update ? 'Get update' : 'GameBanana page'}</button>
  {:else}
    <button class="btn" onclick={() => act.openFolder(details?.dir)}><Icon name="folder" size={15} />Open folder</button>
  {/if}
  <button class="btn danger" onclick={() => act.removeMod(sel.id)}><Icon name="trash" size={15} />Uninstall</button>
{/snippet}

{#snippet pane()}
  <aside class="details" aria-label="Mod details" style:flex-basis="{store.layout.details}px">
    {#if !sel}
      <div class="empty"><p>Select a mod to see its details.</p></div>
    {:else}
      <div class="tabs">
        <div class="tablist" role="tablist">
        {#each tabs as [id, label] (id)}
          <button role="tab" aria-selected={detailTab === id} class:active={detailTab === id} onclick={() => (detailTab = id as typeof detailTab)}>{label}</button>
        {/each}
        </div>
        {#if store.showcase}<button class="btn icon ghost" aria-label="Close details" onclick={() => (paneOpen = false)}><Icon name="x" size={16} /></button>{/if}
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
            {#if store.showcase}
              <!-- The picture already fills the window. -->
              {#if !isGb}<button class="btn" onclick={setImage}><Icon name="image" size={15} />{preview ? 'Change picture…' : 'Add a picture…'}</button>{/if}
            {:else if preview && isGb}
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
              {#if !store.showcase}<dt>ID</dt><dd class="mono id">{sel.id}</dd>{#if details}<dt>Folder</dt><dd class="mono id">{details.dir}</dd>{/if}{/if}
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
        {:else if detailTab === 'conflicts'}
          {#if !shared.length}
            <p class="muted">No other enabled mod changes the same files.</p>
          {:else}
            <ul class="shared">
              {#each shared.slice(0, 500) as c, i (i)}
                <li>
                  <span class="mono truncate" title={c.key}>{c.key}</span>
                  <span class="mono {c.result === 'wins' ? 'under' : c.result === 'loses' ? 'over' : 'muted'}">{c.result}</span>
                  <span class="muted truncate" title={c.others}>{c.kind}, {c.others}</span>
                </li>
              {/each}
            </ul>
            {#if shared.length > 500}<p class="muted">and {shared.length - 500} more</p>{/if}
            <button class="btn" onclick={() => (store.conflictsOpen = true)}>All conflicts…</button>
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
        {#if !editing && !store.showcase}
          <div class="actions">
            {@render modActions(sel)}
          </div>
        {/if}
      </div>
    {/if}
  </aside>
{/snippet}

{#snippet toolbar()}
<div class="toolbar">
  <label for="profile" class="sr-only">Profile</label>
  <select id="profile" class="field" title="Profile" value={snap?.settings.current_profile} onchange={(e) => store.run(() => api.profileSelect(e.currentTarget.value))}>
    {#each snap?.profiles ?? [] as p (p)}<option value={p}>{p}</option>{/each}
  </select>
  {#if store.mods.length}
    <div class="seg" role="group" aria-label="Show mods as">
      <button class:on={store.showcase} aria-pressed={store.showcase} onclick={() => (store.layout.modList = 'showcase')}><Icon name="image" size={15} />Showcase</button>
      <button class:on={!store.showcase} aria-pressed={!store.showcase} onclick={() => (store.layout.modList = 'list')}><Icon name="list" size={15} />List</button>
    </div>
  {/if}
  <label for="filter" class="sr-only">Filter mods</label>
  <div class="search">
    <Icon name="search" size={15} />
    <input id="filter" placeholder={store.showcase ? 'Filter mods' : 'Name, ID or RDB'} bind:value={filter} />
  </div>
  <button class="btn" onclick={act.installArchives}><Icon name="plus" size={16} />Install…</button>
  <button class="btn icon" aria-label="Install a mod folder…" title="Install a mod folder…" onclick={act.installFolder}><Icon name="folder" size={16} /></button>
  {#if !store.showcase}<ApplyBar />{/if}
</div>
{/snippet}

{#if store.showcase}
  <div class="art" aria-hidden="true">
    {#key shown?.key}
      {#if shown?.url}
        <div class="art-img" class:off={!sel?.enabled} style:background-image={`url("${shown.url}")`} transition:fade={artFade}></div>
      {:else}
        <img class="emblem" src={emblem} alt="" transition:fade={artFade} />
      {/if}
    {/key}
  </div>
  <div class="showcase">
    <div class="col">
      {@render toolbar()}
      <section class="list" aria-label="Load order">
        {#if visible.length === 0}
          <div class="empty"><h2>No match</h2><p>No installed mod matches “{filter}”.</p></div>
        {:else}
          <ol class="strips" class:reordering={!!drag}>
            {#each visible as { m, i }, k (m.id)}
              {@const st = status(m)}
              <!-- Clicking anywhere selects; the name button and the list's keys do the same from the keyboard. -->
              <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
              <li
                bind:this={rows[k]}
                class="strip on-art"
                class:selected={store.selectedId === m.id}
                class:off={!m.enabled}
                class:drop-before={drag && drag.to === k && drag.from !== k && drag.from !== k - 1}
                class:drop-after={drag && drag.to === visible.length && k === visible.length - 1 && drag.from !== k}
                class:dragging={drag?.id === m.id}
                onclick={() => (store.selectedId = m.id)}
                onpointerdown={(e) => onRowPointerDown(e, m.id, k)}
                oncontextmenu={(e) => openMenu(e, m.id)}
              >
                <ModArt id={m.id} previewAt={m.preview_at} />
                <div class="strip-text">
                  <span class="num" title="Priority: 0 wins every conflict">{i}</span>
                  <div class="strip-main">
                    <div class="name-cell">{@render nameCell(m)}</div>
                    <div class="strip-sub truncate {st.cls}">{st.text || m.category || 'No category'}</div>
                  </div>
                  {@render onOff(m)}
                </div>
              </li>
            {/each}
          </ol>
        {/if}
      </section>
    </div>

    <section class="stage" aria-label="Selected mod">
      <div class="stage-body">
        {#if paneOpen}
          <Resizer bind:size={store.layout.details} axis="x" reverse min={260} max={() => window.innerWidth * 0.5} initial={LAYOUT_DEFAULTS.details} label="Resize the details pane" />
          {@render pane()}
        {/if}
      </div>
      <div class="caption on-art">
        {#if sel && !paneOpen}
          <h2 class="hero">{sel.name}</h2>
          <p class="hero-by">{[sel.category, sel.author && `by ${sel.author}`, sel.version && `(version ${sel.version})`].filter(Boolean).join(' ')}</p>
          {#if relatedMods.length}
            <ul class="hero-rel">
              {#each relatedMods.slice(0, 3) as { m, over, files } (m.id)}
                <li><span class={over ? 'over' : 'under'}>{over ? 'Loses' : 'Wins'} {nFiles(files)}</span> {over ? 'to' : 'over'} <button class="rel-name" onclick={() => (store.selectedId = m.id)}>{m.name}</button></li>
              {/each}
              {#if relatedMods.length > 3}<li><button class="rel-name" onclick={() => openPane('info')}>and {relatedMods.length - 3} more</button></li>{/if}
            </ul>
          {/if}
          {#if sel.unknown || sel.warnings.length || missingDlc(sel).length}
            <button class="hero-warn" onclick={() => openPane('info')}><Icon name="warn" size={15} />This mod may not fully work. See why</button>
          {/if}
        {/if}
        <div class="foot">
          {#if sel}
            <button class="btn" aria-expanded={paneOpen && detailTab === 'info'} onclick={() => openPane('info')}>Details</button>
            {#if sel.options.length > 1}<button class="btn" aria-expanded={paneOpen && detailTab === 'options'} onclick={() => openPane('options')}>Options</button>{/if}
            {@render modActions(sel)}
          {/if}
          <ApplyBar />
        </div>
      </div>
    </section>
  </div>
{:else}
{@render toolbar()}

<div class="split">
  <section class="list" aria-label="Load order">
    {#if store.mods.length === 0}
      <div class="empty">
        <img src={emblem} alt="" width="150" height="150" class="empty-emblem" />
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
            <th class="c-pos" title="Priority: 0 wins every conflict; new mods go to the bottom">#</th>
            <th>Name</th>
            <th class="c-num" title="Shared files this mod wins">Wins</th>
            <th class="c-num" title="Shared files another mod wins">Loses</th>
            <th class="c-num" title="Assets that aren't in your game version; they are skipped">Missing</th>
            <th class="c-num" title="Game assets it replaces">Assets</th>
            <th class="c-num" title="Other files it adds">Files</th>
            <th class="c-size">Size</th>
            <th class="c-rdb" title="Game tables that get patched">RDB</th>
            <th class="c-ver">Version</th>
            <th class="c-gb" title="GameBanana mod ID">GB ID</th>
          </tr>
        </thead>
        <tbody>
          {#each visible as { m, i }, k (m.id)}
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
                {@render onOff(m)}
              </td>
              <td class="c-pos">
                {i}
                <!-- The conflict line: up to what beats the selected mod, down to what it beats. -->
                {#if i >= span.top && i <= selPos && span.top < selPos}<span class="line over" class:from={i === span.top} class:to={i === selPos}></span>{/if}
                {#if i >= selPos && i <= span.bottom && span.bottom > selPos}<span class="line under" class:from={i === selPos} class:to={i === span.bottom}></span>{/if}
                {#if related.has(m.id)}<span class="node {related.get(m.id)?.over ? 'over' : 'under'}"></span>{:else if i === selPos && related.size}<span class="node self"></span>{/if}
              </td>
              <td class="c-name"><div class="name-cell">{@render nameCell(m)}</div></td>
              <td class="c-num">{@render count(m, m.wins, 'under')}</td>
              <td class="c-num">{@render count(m, m.loses, 'over')}</td>
              <td class="c-num" class:bad={m.unknown > 0}>{m.unknown || '-'}</td>
              <td class="c-num">{m.assets}</td>
              <td class="c-num">{m.files}</td>
              <td class="c-size">{humanSize(m.size)}</td>
              <td class="c-rdb truncate" title={m.rdbs.join('\n')}>{m.rdbs.map((r) => r.replace(/\.rdb$/, '')).join(', ') || '-'}</td>
              <td class="c-ver truncate" title={m.version}>{m.version || '-'}</td>
              <td class="c-gb">{m.gb_id ?? '-'}</td>
            </tr>
          {/each}
        </tbody>
        <tfoot>
          <tr>
            <td colspan="3"></td>
            <td>{totals.n} enabled</td>
            <td colspan="2"></td>
            <td class="c-num" class:bad={totals.unknown > 0}>{totals.unknown || '-'}</td>
            <td class="c-num">{totals.assets}</td>
            <td class="c-num">{totals.files}</td>
            <td class="c-size">{humanSize(totals.size)}</td>
            <td colspan="3"></td>
          </tr>
        </tfoot>
      </table>
    {/if}
  </section>

  {#if store.mods.length}
    <Resizer bind:size={store.layout.details} axis="x" reverse min={260} max={() => window.innerWidth * (window.innerWidth > 1050 ? 0.6 : 0.36)} initial={LAYOUT_DEFAULTS.details} label="Resize the details pane" />
    {@render pane()}
  {/if}
</div>

{/if}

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
  .toolbar .seg {
    align-self: center;
  }
  .toolbar .seg button {
    min-height: 30px;
    padding: 0 10px;
    font-size: 13px;
  }
  .toolbar .btn,
  .toolbar .field {
    min-height: 32px;
  }
  .toolbar .btn.icon {
    width: 32px;
  }

  /* Showcase: the picture sits behind everything, faded into the page where text goes. */
  .art {
    position: fixed;
    inset: 0 0 0 clamp(270px, 29vw, 380px);
    z-index: -1;
    overflow: hidden;
  }
  .art::after {
    content: '';
    position: absolute;
    inset: 0;
    background: linear-gradient(90deg, var(--bg), transparent 200px);
  }
  .art-img {
    position: absolute;
    inset: 0;
    background: 50% 22% / cover no-repeat;
  }
  .art-img.off {
    filter: grayscale(1) brightness(0.5);
  }
  .emblem {
    position: absolute;
    inset: 0;
    margin: auto;
    width: min(60%, 460px);
    opacity: 0.35;
    mask: radial-gradient(circle closest-side, #000 76%, transparent 84%);
  }
  .empty-emblem {
    mask: radial-gradient(circle closest-side, #000 76%, transparent 84%);
  }
  .showcase {
    flex: 1;
    min-height: 0;
    display: flex;
  }
  .col {
    flex: 0 0 clamp(300px, 32vw, 410px);
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .col .toolbar {
    padding: var(--space-3) var(--space-2) var(--space-3) var(--space-4);
    border: 0;
    background: transparent;
  }
  .col .toolbar select,
  .col .search {
    flex: 1 1 90px;
    width: auto;
    min-width: 0;
  }
  /* Fills the first row next to the view switch, so the filter starts the second. */
  .col .toolbar select {
    flex-basis: calc(100% - 180px);
  }
  .col .list {
    border: 0;
  }
  .strips {
    list-style: none;
    margin: 0;
    padding: 2px var(--space-2) var(--space-3) var(--space-4);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .strips.reordering,
  .strips.reordering * {
    cursor: grabbing;
  }
  .strip {
    position: relative;
    flex: 0 0 104px;
    border-radius: var(--radius);
    user-select: none;
  }
  .strip > :global(.mod-art) {
    border-radius: inherit;
  }
  /* Scrim, then the selection ring on top of the picture. */
  .strip::after {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: inherit;
    background: linear-gradient(0deg, color-mix(in srgb, var(--scrim) 88%, transparent), color-mix(in srgb, var(--scrim) 66%, transparent) 50%, transparent 78%);
    transition: box-shadow var(--ease);
  }
  .strip:hover::after {
    box-shadow: inset 0 0 0 2px var(--accent-line);
  }
  .strip.selected::after {
    box-shadow: inset 0 0 0 3px var(--accent);
  }
  .strip.off > :global(.mod-art) {
    filter: grayscale(1) brightness(0.45);
  }
  .strip.off .name {
    color: var(--text-soft);
  }
  .strip.dragging {
    opacity: 0.4;
  }
  .strip.drop-before::before,
  .strip.drop-after::before {
    content: '';
    position: absolute;
    z-index: 2;
    left: 0;
    right: 0;
    height: 3px;
    background: var(--accent);
  }
  .strip.drop-before::before {
    top: -5px;
  }
  .strip.drop-after::before {
    bottom: -5px;
  }
  .strip-text {
    position: absolute;
    z-index: 1;
    inset: auto 0 0;
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: 0 14px 10px;
  }
  .num {
    min-width: 22px;
    font-size: 26px;
    font-weight: 700;
    line-height: 1;
    font-variant-numeric: tabular-nums;
  }
  .strip-main {
    flex: 1;
    min-width: 0;
  }
  .strip .name {
    font-size: 16px;
    font-weight: 600;
    line-height: 1.25;
  }
  .strip-sub {
    font-size: 13px;
    color: var(--text-soft);
  }
  .strip-sub.over {
    color: var(--warn);
  }
  .strip-sub.under {
    color: var(--ok);
  }
  .strip-sub.bad {
    color: var(--danger);
  }
  .strip .check {
    width: 24px;
    height: 24px;
    flex-shrink: 0;
    border: 2px solid var(--text-soft);
  }
  .strip .check.on {
    border-color: var(--accent);
    background: var(--accent);
    color: var(--on-accent);
  }
  .stage {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .stage-body {
    flex: 1;
    min-height: 0;
    display: flex;
    justify-content: flex-end;
  }
  .stage .details {
    flex-shrink: 1;
    margin: var(--space-3) var(--space-4) 0 0;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .caption {
    position: relative;
    padding: 0 var(--space-5) var(--space-4) 40px;
  }
  /* Starts above the text, so every line sits on the dark part. */
  .caption::before {
    content: '';
    position: absolute;
    inset: -110px 0 0;
    z-index: -1;
    pointer-events: none;
    background: linear-gradient(transparent, color-mix(in srgb, var(--scrim) 74%, transparent) 110px, color-mix(in srgb, var(--scrim) 94%, transparent));
    mask: linear-gradient(90deg, transparent, #000 40px);
  }
  .hero {
    max-width: 16em;
    font-size: clamp(30px, 4vw, 52px);
    font-weight: 700;
    line-height: 1.04;
    letter-spacing: -0.01em;
    text-wrap: balance;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    overflow: hidden;
  }
  .hero-by {
    margin: var(--space-2) 0 0;
    font-size: 16px;
    color: var(--text-soft);
  }
  .hero-rel {
    list-style: none;
    margin: var(--space-2) 0 0;
    padding: 0;
    font-size: 15px;
  }
  .hero-rel .rel-name {
    font-weight: 600;
  }
  .hero-warn {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: var(--space-2);
    padding: 2px 0;
    border: 0;
    background: transparent;
    color: var(--warn);
    font-weight: 600;
    cursor: pointer;
  }
  .hero-warn:hover {
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .foot {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    margin-top: var(--space-4);
  }
  .foot :global(.btn) {
    min-height: 38px;
    padding: 0 var(--space-4);
    font-size: 14px;
  }
  .foot .btn[aria-expanded='true'] {
    border-color: var(--accent);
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
    /* Keeps a row picked from the keyboard clear of the table's fixed header and totals. */
    scroll-padding: 34px 0;
  }
  th:not(.c-num, .c-size) {
    text-align: left;
  }
  table {
    width: 100%;
    min-width: 900px;
    border-collapse: collapse;
    table-layout: fixed;
  }
  thead th {
    position: sticky;
    top: 0;
    z-index: 1;
    padding: 6px;
    background: var(--surface);
    border-bottom: 1px solid var(--line);
    font-size: 12px;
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
  tbody tr + tr td {
    border-top: 1px solid color-mix(in srgb, var(--line) 45%, transparent);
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
    width: 56px;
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
  .c-num {
    width: 57px;
  }
  .c-size {
    width: 76px;
  }
  .c-num,
  .c-size {
    text-align: right;
  }
  .c-rdb {
    width: 14%;
    padding-left: var(--space-4);
  }
  .c-ver {
    width: 64px;
  }
  .c-gb {
    width: 62px;
  }
  td:not(.c-name) {
    font-family: var(--font-mono);
    font-size: 12px;
    color: var(--text-soft);
  }
  td.bad {
    color: var(--danger);
  }
  tfoot td {
    position: sticky;
    bottom: 0;
    z-index: 1;
    background: var(--surface);
    border-top: 1px solid var(--line);
    font-weight: 600;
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
  .tablist {
    display: flex;
    margin-right: auto;
  }
  .tabs {
    display: flex;
    align-items: center;
    padding: 0 var(--space-2);
    border-bottom: 1px solid var(--line);
  }
  .tabs [role='tab'] {
    min-height: 38px;
    padding: 0 14px;
    border: 0;
    background: transparent;
    color: var(--muted);
    font-weight: 600;
    cursor: pointer;
    transition: color var(--ease), box-shadow var(--ease);
  }
  .tabs [role='tab']:hover {
    color: var(--text);
  }
  .tabs [role='tab'].active {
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
    padding: 0 4px;
    margin: 0 -4px;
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
    flex-shrink: 0;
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
  .id {
    overflow-wrap: anywhere;
    user-select: text;
  }
  .shared {
    list-style: none;
    margin: 0;
    padding: 0;
    user-select: text;
  }
  .shared li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    column-gap: var(--space-3);
    padding: 6px 0;
    border-bottom: 1px solid var(--line);
  }
  .shared li .truncate:last-child {
    grid-column: 1 / -1;
    font-size: 12px;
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
</style>
