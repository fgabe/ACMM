<script lang="ts">
  import Modal from './Modal.svelte';
  import * as act from '../lib/actions';
  import { store } from '../lib/store.svelte';

  const snap = $derived(store.snap);
  const game = $derived(snap?.settings.game_source);

  const credits: [string, string, string][] = [
    ['SolidLink95', 'Age of Calamity mod merger (rdb_tool fork) that ACMM grew from', 'https://github.com/SolidLink95/rdb_tool'],
    ['Raytwo', 'rdb_tool: the RDB format and KTID hash', 'https://github.com/Raytwo/rdb_tool'],
    ['Fl4sh_#9174', 'FPS, resolution and graphics patches used by the Performance panel', 'https://gamebanana.com/members/3083977'],
    ['GameBanana', 'Mod hosting and the public API behind Browse', 'https://gamebanana.com/games/8483'],
    ['TKMM / UKMM', 'The mod managers whose layout inspired this one', 'https://github.com/TKMM-Team/Tkmm'],
  ];

  function close() {
    store.aboutOpen = false;
  }
</script>

<Modal title="About ACMM" width={520} onclose={close}>
  <div class="head">
    <svg width="48" height="48" viewBox="0 0 34 34" aria-hidden="true" class="mark">
      <path d="M17 3 C10 10 6 15 6 21 a11 11 0 0 0 22 0 C28 15 24 10 17 3 Z" fill="none" stroke="currentColor" stroke-width="2.4" />
      <circle cx="17" cy="21" r="4.5" fill="currentColor" />
    </svg>
    <div>
      <div class="name">ACMM <span class="version mono">{snap?.version}</span></div>
      <div class="muted">Age of Calamity Mod Manager: installs, orders and merges mods for Hyrule Warriors: Age of Calamity on Switch emulators and consoles.</div>
    </div>
  </div>

  <dl>
    <dt>Game</dt>
    <dd>
      {#if game}
        {game.version ?? '?'} · build <span class="mono">{game.build_id?.slice(0, 16) ?? '?'}…</span> · {game.dlc_packs.length ? `DLC pack ${game.dlc_packs.join(', ')}` : 'no DLC'}
      {:else if snap?.settings.romfs}
        From a RomFS dump folder
      {:else}
        Not set up yet
      {/if}
    </dd>
    <dt>Data</dt>
    <dd class="mono truncate" title={snap?.app_dir}>{snap?.app_dir}</dd>
  </dl>

  <div>
    <div class="eyebrow">Credits</div>
    <ul class="credits">
      {#each credits as [who, what, url] (who)}
        <li>
          <a href={url} onclick={(e) => { e.preventDefault(); act.openLink(url); }}>{who}</a>
          <span class="muted">{what}</span>
        </li>
      {/each}
    </ul>
  </div>

  <p class="muted small">ACMM never ships game files or keys. It reads your own game dump and keys, and downloads mods and patches from their authors' pages.</p>

  {#snippet footer()}
    <button class="btn" onclick={() => act.openFolder(snap?.app_dir)}>Data folder</button>
    <button class="btn" onclick={() => act.openLink('https://github.com/fgabe/acmm')}>Project page</button>
    <button class="btn primary" onclick={close}>Close</button>
  {/snippet}
</Modal>

<style>
  .head {
    display: flex;
    gap: var(--space-4);
    align-items: flex-start;
  }
  .mark {
    color: var(--accent);
    flex-shrink: 0;
  }
  .name {
    font-family: var(--font-display);
    font-size: 26px;
    font-weight: 700;
    letter-spacing: 0.04em;
    line-height: 1.1;
    margin-bottom: 4px;
  }
  .version {
    font-family: var(--font-mono);
    font-size: 13px;
    font-weight: 400;
    color: var(--muted);
    letter-spacing: 0;
  }
  dl {
    margin: 0;
    display: grid;
    grid-template-columns: 60px minmax(0, 1fr);
    gap: 6px var(--space-3);
    font-size: 13px;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
  }
  .credits {
    list-style: none;
    margin: 6px 0 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 13px;
  }
  .credits li {
    display: flex;
    flex-direction: column;
  }
  .credits a {
    color: var(--accent);
    font-weight: 600;
    text-decoration: none;
  }
  .credits a:hover {
    text-decoration: underline;
  }
  p {
    margin: 0;
    line-height: 1.5;
  }
  .small {
    font-size: 12.5px;
  }
</style>
