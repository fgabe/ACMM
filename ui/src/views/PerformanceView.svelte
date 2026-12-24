<script lang="ts">
  import { api, PERF_BUILD, PERF_SOURCE_MODS, type EmulatorInfo, type PerfSettings, type Tier } from '../lib/api';
  import * as act from '../lib/actions';
  import Icon from '../lib/Icon.svelte';
  import ApplyBar from '../components/ApplyBar.svelte';
  import { store } from '../lib/store.svelte';

  // Low / Mid / High also set the emulator's settings for this game on Apply (Eden for now).
  // The game draws its menus at 1080p, so sharpness above that comes from the emulator's
  // scale (High follows the screen) rather than a bigger 3D-only patch.
  type Preset = { id: string; tier?: Tier; label: string; note: string; values?: Omit<PerfSettings, 'enabled' | 'preset'> };
  const PRESETS: Preset[] = [
    {
      id: 'handheld',
      tier: 'low',
      label: 'Low',
      note: '30 FPS, game resolution, lighter effects',
      values: { fps60: false, dynamic_fps: true, resolution: null, wide_hud: false, fxaa_off: true, sharper_textures: true, no_depth_of_field: true, no_bloom: false, no_motion_blur: true, far_draw: false },
    },
    {
      id: 'balanced',
      tier: 'mid',
      label: 'Mid',
      note: '60 FPS, 1080p, emulator at 1×',
      values: { fps60: true, dynamic_fps: true, resolution: [1920, 1080], wide_hud: false, fxaa_off: true, sharper_textures: true, no_depth_of_field: false, no_bloom: false, no_motion_blur: false, far_draw: false },
    },
    {
      id: 'high',
      tier: 'high',
      label: 'High',
      note: '60 FPS, 1080p, emulator scaled to your screen',
      values: { fps60: true, dynamic_fps: true, resolution: [1920, 1080], wide_hud: false, fxaa_off: true, sharper_textures: true, no_depth_of_field: false, no_bloom: false, no_motion_blur: false, far_draw: false },
    },
    { id: 'custom', label: 'Custom', note: 'Your own settings; the emulator is left alone' },
  ];

  let emu = $state<EmulatorInfo | null>(null);
  $effect(() => {
    void store.snap;
    api.emulatorInfo().then((i) => (emu = i)).catch(() => (emu = null));
  });
  const hwLine = $derived(
    emu
      ? [emu.hardware.gpu, emu.hardware.vram_mb ? `${Math.round(emu.hardware.vram_mb / 1024)} GB` : null, `${emu.hardware.threads} threads`, `${Math.round(emu.hardware.ram_mb / 1024)} GB RAM`]
          .filter(Boolean)
          .join(' · ')
      : '',
  );

  async function restoreEmulator() {
    if (emu && (await store.confirm(`Restore ${emu.name}'s settings?`, `Puts ${emu.name}'s settings for Age of Calamity back the way they were before ACMM changed them.`, 'Restore'))) {
      await store.run(() => api.restoreEmulator(), `${emu.name}'s settings restored`);
    }
  }
  const RESOLUTIONS: [string, [number, number] | null][] = [
    ['Game default', null],
    ['720p', [1280, 720]],
    ['900p', [1600, 900]],
    ['1080p', [1920, 1080]],
    ['1440p', [2560, 1440]],
    ['4K', [3840, 2160]],
    ['21:9 1080', [2560, 1080]],
    ['21:9 1440', [3440, 1440]],
  ];

  const perf = $derived(store.snap?.settings.perf);
  const game = $derived(store.snap?.settings.game_source);
  /** Output is a Switch SD card (Atmosphere), where the 60 FPS patch can't run. */
  const onSwitch = $derived(/atmosphere[\\/]contents[\\/]01002b00111a2000[\\/]?$/i.test(store.snap?.merged_output ?? ''));
  const buildMatch = $derived(game?.build_id ? game.build_id.toUpperCase() === PERF_BUILD : null);
  let customW = $state('1920');
  let customH = $state('1080');

  // A string, so other changes don't reset what's being typed.
  const savedRes = $derived(perf?.resolution?.join('x') ?? '');
  $effect(() => {
    if (savedRes) [customW, customH] = savedRes.split('x');
  });

  const isWide = $derived(!!perf?.resolution && perf.resolution[0] / perf.resolution[1] > 2.1);
  const resIndex = $derived(
    perf ? RESOLUTIONS.findIndex(([, r]) => (r === null ? perf.resolution === null : !!perf.resolution && r[0] === perf.resolution[0] && r[1] === perf.resolution[1])) : -1,
  );
  const replacedMods = $derived(store.mods.filter((m) => m.enabled && m.gb_id !== null && PERF_SOURCE_MODS.includes(m.gb_id)));

  function update(patch: Partial<PerfSettings>, custom = true) {
    if (!perf) return;
    const next: PerfSettings = { ...perf, ...patch, ...(custom ? { preset: 'custom' } : {}) };
    // The 21:9 HUD fix only makes sense at a 21:9 size.
    if (!next.resolution || next.resolution[0] / next.resolution[1] <= 2.1) next.wide_hud = false;
    store.run(() => api.setPerf(next));
  }

  function applyPreset(p: Preset) {
    if (p.values) update({ ...p.values, preset: p.id }, false);
    else update({ preset: p.id }, false);
  }

  function setCustom() {
    const w = parseInt(customW, 10);
    const h = parseInt(customH, 10);
    if (!(w >= 640 && w <= 7680 && h >= 360 && h <= 4320)) {
      store.toast('error', 'Pick a width between 640 and 7680 and a height between 360 and 4320.');
      return;
    }
    update({ resolution: [w, h] });
  }

  const lines = $derived.by(() => {
    if (!perf) return [];
    const out: string[] = [];
    out.push(`fps        ${perf.fps60 && !onSwitch ? `60 (cutscenes 30)${perf.dynamic_fps ? ', dynamic' : ''}` : 'game default (30)'}`);
    out.push(`docked     ${perf.resolution ? `${perf.resolution[0]}×${perf.resolution[1]}` : 'game default'}`);
    if (perf.wide_hud) out.push('hud        21:9 fix');
    const g = GRAPHICS.filter((x) => perf[x.key]).map((x) => x.short);
    out.push(`graphics   ${g.length ? g.join(', ') : 'game default'}`);
    return out;
  });

  type Toggle = 'fxaa_off' | 'sharper_textures' | 'no_depth_of_field' | 'no_bloom' | 'no_motion_blur' | 'far_draw';
  const GRAPHICS: { key: Toggle; label: string; short: string; note: string }[] = [
    { key: 'fxaa_off', label: 'Turn off FXAA', short: 'no FXAA', note: 'Sharper edges, slightly cheaper. Some jaggies come back.' },
    { key: 'sharper_textures', label: 'Sharper textures', short: 'sharp textures', note: 'Better LOD / mipmap bias for distant textures.' },
    { key: 'no_depth_of_field', label: 'Turn off depth of field', short: 'no DoF', note: 'No background blur. Saves GPU.' },
    { key: 'no_bloom', label: 'Turn off bloom', short: 'no bloom', note: 'No glow around bright lights.' },
    { key: 'no_motion_blur', label: 'Turn off motion blur', short: 'no motion blur', note: 'Clearer image in fast movement.' },
    { key: 'far_draw', label: 'Longer draw distance and better shadows', short: 'far draw', note: 'More detail far away. Costs GPU and memory.' },
  ];

  /** Known problems that apply to the current settings (from players' reports on GameBanana). */
  const known = $derived.by(() => {
    if (!perf?.enabled) return [];
    const out: string[] = [];
    const pixels = perf.resolution ? perf.resolution[0] * perf.resolution[1] : 0;
    if (perf.fps60 && !onSwitch)
      out.push("If your PC can't hold 60 FPS, the game runs in slow motion rather than dropping frames. Use 30 if that happens.");
    if (perf.fps60 && !onSwitch) out.push('Flurry Rush can freeze for a second after the second hit with the 60 FPS patch.');
    if (pixels > 1920 * 1080 || perf.far_draw)
      out.push('The blood moon cutscene in "All Hyrule, United" can crash at high resolution or with longer draw distance. Set your emulator\'s memory layout to 8 GB, or lower these for that mission.');
    if (perf.far_draw) out.push('Eden can draw lines along the bottom and right edges with longer draw distance. Turn it off if you see them.');
    return out;
  });
</script>

{#if perf}
  <div class="toolbar">
    <h1>Performance</h1>
    <label class="switch-label">
      <button
        class="switch"
        class:on={perf.enabled}
        role="switch"
        aria-checked={perf.enabled}
        aria-label="Include performance patches in the merge"
        onclick={() => update({ enabled: !perf.enabled }, false)}><span></span></button
      >
      Include in merge
    </label>
    {#if buildMatch === true}
      <span class="target ok"><Icon name="check" size={14} stroke={2.4} />Matches your game ({game?.version ?? '1.3.0'})</span>
    {:else if buildMatch === false}
      <span class="target bad"><Icon name="warn" size={14} />Your game is {game?.version ?? 'a different version'}; these patches are for 1.3.0 and won't apply</span>
    {:else}
      <span class="target muted" title="Use your .xci/.nsp in Settings to have this checked"><Icon name="check" size={14} stroke={2.4} />Patches for game version 1.3.0</span>
    {/if}
    <ApplyBar />
  </div>

  <div class="split" class:off={!perf.enabled}>
    <section class="presets" aria-label="Presets">
      <div class="eyebrow">Presets</div>
      {#each PRESETS as p (p.id)}
        <button class="preset" class:on={perf.preset === p.id} aria-pressed={perf.preset === p.id} disabled={!perf.enabled} onclick={() => applyPreset(p)}>
          <span class="p-label">{p.label}{#if p.tier && emu?.writable && emu.recommended === p.tier}<span class="rec">Recommended</span>{/if}</span>
          <span class="muted small">{p.note}</span>
        </button>
      {/each}
      <div class="spacer"></div>
      {#if emu?.writable}
        <p class="muted small">Recommended from your PC: {hwLine}.</p>
      {/if}
    </section>

    <section class="settings" aria-label="Settings">
      {#if !perf.enabled}
        <div class="notice">Turn on <strong>Include in merge</strong> to add these patches the next time you Apply.</div>
      {/if}

      <div class="group">
        <div class="g-head"><h2>Frame rate</h2><span class="muted small">CPU cost rises with FPS</span></div>
        <div class="seg" role="radiogroup" aria-label="Frame rate">
          <button role="radio" aria-checked={!perf.fps60} class:on={!perf.fps60} disabled={!perf.enabled} onclick={() => update({ fps60: false })}>30 (default)</button>
          <button role="radio" aria-checked={perf.fps60} class:on={perf.fps60} disabled={!perf.enabled || onSwitch} onclick={() => update({ fps60: true })}>60 · cutscenes 30</button>
        </div>
        {#if onSwitch}
          <p class="muted small">60 FPS only works on emulators: on a real Switch the patch crashes the game, so it's never written to your SD card.</p>
        {/if}
        {#if perf.fps60}
          <label class="check-row">
            <input type="checkbox" checked={perf.dynamic_fps} disabled={!perf.enabled} onchange={(e) => update({ dynamic_fps: e.currentTarget.checked })} />
            Dynamic frame pacing <span class="muted small">(Fl4sh's companion patch to the system's frame pacing, recommended)</span>
          </label>
        {/if}
      </div>

      <div class="group">
        <div class="g-head"><h2>Docked resolution</h2><span class="muted small">GPU cost rises with pixels</span></div>
        <div class="seg wrap" role="radiogroup" aria-label="Resolution">
          {#each RESOLUTIONS as [label, r], i (label)}
            <button role="radio" aria-checked={resIndex === i} class:on={resIndex === i} disabled={!perf.enabled} onclick={() => update({ resolution: r })}>{label}</button>
          {/each}
        </div>
        <div class="custom">
          <label for="pf-w" class="muted">Custom</label>
          <input id="pf-w" class="field mono" inputmode="numeric" bind:value={customW} disabled={!perf.enabled} aria-label="Width" />
          <span class="muted">×</span>
          <input id="pf-h" class="field mono" inputmode="numeric" bind:value={customH} disabled={!perf.enabled} aria-label="Height" onkeydown={(e) => e.key === 'Enter' && setCustom()} />
          <button class="btn" disabled={!perf.enabled} onclick={setCustom}>Set</button>
        </div>
        {#if isWide}
          <label class="check-row">
            <input type="checkbox" checked={perf.wide_hud} disabled={!perf.enabled} onchange={(e) => update({ wide_hud: e.currentTarget.checked })} />
            21:9 HUD fix <span class="muted small">(keeps the HUD in place; the minimap may shift a little)</span>
          </label>
        {/if}
      </div>

      <div class="group">
        <div class="g-head"><h2>Graphics</h2><span class="muted small">each one on its own</span></div>
        <div class="choices">
          {#each GRAPHICS as g (g.key)}
            <label class="choice" class:on={perf[g.key]}>
              <input type="checkbox" checked={perf[g.key]} disabled={!perf.enabled} onchange={(e) => update({ [g.key]: e.currentTarget.checked })} />
              <span class="c-text"><span class="c-label">{g.label}</span><span class="muted small">{g.note}</span></span>
            </label>
          {/each}
        </div>
      </div>
    </section>

    <aside class="summary" aria-label="Summary">
      <div class="eyebrow">What gets written</div>
      <pre class="code mono">{perf.enabled ? lines.join('\n') : 'nothing (panel off)'}</pre>
      {#if onSwitch}
        <p class="soft small">One IPS patch in <span class="mono">atmosphere/exefs_patches/ACMM/</span> on your SD card, merged with any other executable patches from your mods.</p>
      {:else}
        <p class="soft small">One combined patch file in the merged mod's <span class="mono">exefs</span> folder, merged with any other executable patches from your mods. Yuzu forks and Ryujinx read it directly.</p>
      {/if}
      {#if emu}
        <div class="emu">
          <div class="eyebrow">{emu.name} · this game's settings</div>
          {#if !emu.writable}
            <p class="soft small">ACMM can only change Eden's settings for now. Keep {emu.name}'s resolution scale at 1× while this panel sets a resolution, otherwise both multiply.</p>
          {:else if perf.enabled && emu.tier}
            {#if emu.changes.length}
              <p class="soft small">Apply also sets, for Age of Calamity only:</p>
              <ul class="changes">
                {#each emu.changes as c (c.label)}<li><span>{c.label}</span><span class="mono">{c.from ?? 'default'} → {c.to}</span></li>{/each}
              </ul>
            {:else}
              <p class="ok-line small"><Icon name="check" size={14} stroke={2.4} />Already set for this preset.</p>
            {/if}
          {:else}
            <p class="soft small">Custom leaves {emu.name}'s settings alone.</p>
            {#each emu.warnings as w, i (i)}<div class="notice warn">{w}</div>{/each}
          {/if}
          {#if emu.has_backup}
            <button class="btn" onclick={restoreEmulator}>Restore {emu.name}'s settings</button>
          {/if}
        </div>
      {/if}
      {#if known.length}
        <div class="known">
          <div class="eyebrow">Known issues with these settings</div>
          <ul>
            {#each known as k, i (i)}<li>{k}</li>{/each}
          </ul>
        </div>
      {/if}
      {#if perf.enabled && replacedMods.length}
        <div class="notice warn">
          {replacedMods.map((m) => m.name).join(', ')} {replacedMods.length === 1 ? 'is' : 'are'} also installed. {replacedMods.length === 1 ? 'Its' : 'Their'} patches are left out of the merge while this panel is on, so nothing stacks.
        </div>
      {/if}
      <div class="spacer"></div>
      <p class="muted small credit">
        Patches by Fl4sh_#9174, downloaded from
        <a href="https://gamebanana.com/mods/505372" onclick={(e) => { e.preventDefault(); act.openLink('https://gamebanana.com/mods/505372'); }}>GameBanana</a>
        the first time they're needed. The resolution patch is re-encoded for the size you pick.
      </p>
    </aside>
  </div>
{/if}

<style>
  .toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-2) var(--space-3);
    border-bottom: 1px solid var(--line);
    background: var(--surface);
    min-height: 49px;
  }
  h1 {
    margin: 0;
    font-size: 20px;
  }
  .switch-label {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-weight: 600;
  }
  .switch {
    width: 40px;
    height: 22px;
    padding: 2px;
    border: 0;
    border-radius: 11px;
    background: var(--switch-off);
    display: flex;
    cursor: pointer;
    transition: background var(--ease);
  }
  .switch span {
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: #fff;
    transition: transform var(--ease);
  }
  .switch.on {
    background: var(--accent);
  }
  .switch.on span {
    transform: translateX(18px);
    background: var(--on-accent);
  }
  .target {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
  }
  .small {
    font-size: 12.5px;
  }
  .target.ok {
    color: var(--ok);
  }
  .target.bad {
    color: var(--warn);
  }
  .soft {
    color: var(--text-soft);
  }
  .split {
    flex: 1;
    display: flex;
    min-height: 0;
  }
  .presets {
    flex: 0 0 250px;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: 14px;
    border-right: 1px solid var(--line);
    background: var(--surface);
    overflow: auto;
  }
  .preset {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
    flex-shrink: 0;
    min-height: 56px;
    padding: 10px 12px;
    border-radius: var(--radius);
    border: 1px solid var(--line);
    background: var(--field);
    text-align: left;
    cursor: pointer;
    transition: border-color var(--ease), background var(--ease);
  }
  .preset:hover:not(:disabled) {
    border-color: var(--muted);
  }
  .preset.on {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .preset:disabled {
    cursor: default;
    opacity: 0.6;
  }
  .p-label {
    font-weight: 700;
  }
  .spacer {
    flex: 1;
  }
  p {
    margin: 0;
    line-height: 1.5;
  }
  .settings {
    flex: 1;
    min-width: 0;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
    padding: var(--space-4) var(--space-5);
  }
  .group {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  .g-head {
    display: flex;
    align-items: baseline;
    gap: 10px;
  }
  h2 {
    margin: 0;
    font-size: 16px;
    font-weight: 700;
  }
  .seg {
    display: inline-flex;
    align-self: flex-start;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .seg.wrap {
    flex-wrap: wrap;
  }
  .seg button {
    min-height: 36px;
    padding: 0 14px;
    border: 0;
    border-right: 1px solid var(--line);
    background: transparent;
    font-weight: 600;
    cursor: pointer;
    transition: background var(--ease);
  }
  .seg button:last-child {
    border-right: 0;
  }
  .seg button:hover:not(:disabled) {
    background: var(--hover);
  }
  .seg button.on {
    background: var(--accent);
    color: var(--on-accent);
  }
  .seg button:disabled {
    cursor: default;
  }
  .custom {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }
  .custom .field {
    width: 76px;
  }
  .check-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    cursor: pointer;
  }
  .check-row input {
    accent-color: var(--accent);
    width: 16px;
    height: 16px;
  }
  .choices {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    overflow: hidden;
    max-width: 620px;
  }
  .choice {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-height: 48px;
    padding: 8px var(--space-3);
    border: 0;
    background: transparent;
    text-align: left;
    cursor: pointer;
  }
  .choice + .choice {
    border-top: 1px solid var(--line);
  }
  .choice:hover:not(:disabled) {
    background: var(--hover);
  }
  .choice.on {
    background: var(--accent-soft);
  }
  .choice input {
    accent-color: var(--accent);
    width: 16px;
    height: 16px;
    flex-shrink: 0;
  }
  .rec {
    margin-left: 8px;
    padding: 1px 6px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--accent-line);
    color: var(--accent);
    font-size: 11px;
    font-weight: 600;
    vertical-align: middle;
  }
  .emu {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
  }
  .emu p {
    margin: 0;
  }
  .emu .btn {
    align-self: flex-start;
  }
  .changes {
    list-style: none;
    margin: 0;
    padding: 0;
    font-size: 12.5px;
  }
  .changes li {
    display: flex;
    justify-content: space-between;
    gap: var(--space-2);
    line-height: 1.7;
  }
  .ok-line {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    color: var(--ok);
  }
  .known ul {
    margin: 4px 0 0;
    padding-left: 18px;
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--warn);
  }
  .known li + li {
    margin-top: 4px;
  }
  .c-text {
    display: flex;
    flex-direction: column;
  }
  .c-label {
    font-weight: 600;
  }
  .split.off .settings .group {
    opacity: 0.55;
  }
  .summary {
    flex: 0 0 290px;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: 14px;
    border-left: 1px solid var(--line);
    background: var(--surface);
    overflow: auto;
  }
  .code {
    margin: 0;
    padding: 10px;
    border-radius: var(--radius);
    background: var(--console);
    border: 1px solid var(--line);
    line-height: 1.8;
    white-space: pre-wrap;
    user-select: text;
  }
  .notice {
    padding: 10px 12px;
    border-radius: var(--radius);
    border: 1px solid var(--line);
    font-size: 12.5px;
    line-height: 1.5;
  }
  .notice.warn {
    border-color: var(--warn-line);
    color: var(--warn);
  }
  .credit a {
    color: var(--accent);
  }
  @media (max-width: 1150px) {
    .summary {
      flex-basis: 240px;
    }
    .presets {
      flex-basis: 210px;
    }
  }
</style>
