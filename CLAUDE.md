# ACMM — Age of Calamity Mod Manager

Mod manager/merger for Hyrule Warriors: Age of Calamity (Switch). Tauri 2 app:

- `crates/acmm-core`: all merging and library logic (RDB/IDRK format, mod install, profiles, merger). No UI code.
- `src-tauri`: the desktop app. `commands.rs` is the only bridge to the UI; `cli.rs` is the headless CLI (same binary, used when arguments are given).
- `ui`: Svelte 5 + TypeScript frontend (Vite). Views in `ui/src/views`, shared pieces in `ui/src/components` and `ui/src/lib`.

Run with `npm install` then `npx tauri dev` from the repo root. Linux needs `webkit2gtk-4.1`.

## UI & Design Guidelines
* Layout: design "C" (TKMM/UKMM-like): menu bar, icon rail, toolbar, table + detail pane, docked bottom panel, accent status bar.
* Theme: dark by default, light available. Accents: malice (default), ancient, sheikah. Green = enabled/success, red = error/conflict loss, yellow = warning.
* All colours, radii and spacing are CSS variables in `ui/src/app.css`; never hard-code colours in components. Shared controls (`.btn`, `.field`, `.eyebrow`, `.empty`) live there too.
* Fonts: Barlow (UI), Barlow Condensed (headings, caps buttons), JetBrains Mono (paths, IDs). Bundled via @fontsource, no network fonts.
* Icons: `ui/src/lib/Icon.svelte` stroke icons. No emoji.
* Interactions: visible hover, active and focus states on every clickable element; keyboard focus must be clearly visible. Use real `<button>`/`<input>` elements.
* Reuse existing components and styles before creating new ones. No new frontend dependencies without asking.

## Before finishing any UI change
* Empty states (no mods, no results, no game files configured) show helpful styled text.
* Long operations (install, merge, apply) show progress/spinner, never a frozen window.
* Layout holds up at small window sizes and when resized; long mod names truncate.
* Errors surface in the UI (toast) with a clear message, not only in the log.
* `npm run check`, `cargo clippy` and `cargo build` pass.
