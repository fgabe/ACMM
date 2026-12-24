<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/logo-white.png">
    <img src=".github/assets/logo-black.png" alt="ACMM logo" width="160">
  </picture>
</p>

<h1 align="center">ACMM</h1>

<p align="center">
  <strong>Age of Calamity Mod Manager</strong><br>
  Install, order and merge mods for <em>Hyrule Warriors: Age of Calamity</em> — on emulators and on Switch.
</p>

<p align="center">
  <img alt="Platforms" src="https://img.shields.io/badge/platforms-Windows%20%7C%20Linux-informational">
</p>

A mod manager and merger for **Hyrule Warriors: Age of Calamity** (Switch), in the spirit of TKMM/UKMM.
It runs on Windows and Linux (Tauri app, with a command-line mode in the same executable).

Normally only one Age of Calamity mod that touches a given `.rdb` file can be active, because each mod ships its own
patched `CharacterEditor.rdb`, `RRPreview.rdb` and so on, and the last one loaded wins. This tool rebuilds those
RDB files from **your own game dump** and merges every enabled mod into one mod folder that the game or emulator loads.

<p align="center">
  <img src=".github/assets/showcase.webp" alt="The Mods view as a showcase: the selected mod's picture fills the window, with the load order beside it" width="820">
  <br>
  <img src=".github/assets/list.webp" alt="The Mods view as a list: a table with conflicts, assets, sizes and patched RDBs for every mod" width="820">
</p>

## Features

- Browse Age of Calamity mods on GameBanana in the app: screenshots, descriptions, one-click install
  (MD5-checked downloads) and update notifications
- Install mods from `.zip`, `.7z`, `.rar` or folders, or drag and drop them onto the window. Recognises every
  layout used on GameBanana: `romfs/…`, `data/0x….file` and extracted `data/<hex>.g1t`-style assets
- Mod options: downloads with several variants (720p / 1080p / 1440p…) install as one mod whose active
  option you can switch, and GameBanana updates replace the matching option in place
- Imports mods already sitting in your emulator's mod folder
- Performance panel: 60 FPS (with optional dynamic frame pacing), any docked resolution (incl. 21:9),
  separate graphics toggles (FXAA, textures, depth of field, bloom, motion blur, draw distance) and known-issue notes, built on
  Fl4sh_#9174's patches (downloaded from GameBanana when needed, never bundled)
- Executable patches (`exefs/*.pchtxt`) from several mods are combined per executable instead of
  overwriting each other; clashing writes are reported
- Priority ordering by drag and drop (higher in the list wins), enable/disable toggles
- Profiles (separate load orders and enabled sets), shareable as a `.acmm` file or a line of text:
  importing reuses installed mods and downloads the GameBanana ones you don't have
- Conflicts view showing which mod wins each overlapping asset or file
- Pre-apply check: assets not in your game version, missing DLC, executable patches for another build,
  packed data without its RDB, and other mods your emulator would load next to the merged one
- Per-mod details: which RDBs it patches, which DLC it needs, assets not in your game version, preview image and info
- One-click **Apply** into Ryujinx, yuzu, Suyu, Sudachi, Torzu, Eden or Citron, a custom folder,
  or an Atmosphere SD card (`atmosphere/contents/01002B00111A2000`, executable patches as IPS in
  `atmosphere/exefs_patches/ACMM/`; the 60 FPS patch is emulator-only)
- Safe output: only files written by the last merge are ever removed (tracked in `.acmm-manifest.json`), and the
  previous merge stays in place until the new one is complete, so a failed Apply never leaves a half-made mod
- Package a mod for sharing: a clean zip in the standard mergeable layout (variants as options) with its info,
  preview and a README, plus an optional ready-to-play zip for people without ACMM
- Extract original game assets by id (decompressed, from the base game, update or DLC), or the originals of
  everything a mod replaces; optionally re-insert them unchanged as a test mod to check the merger in-game
- Command-line mode for scripting

## Setup

1. Start ACMM. A short guide walks you through this the first time, and everything in it is also in **Settings**.
2. Pick your own **`.xci` / `.nsp`** of the game with the latest update (a combined XCI with the update
   works, or the base game and the update NSP together) and your **`prod.keys`**. Files and keys your
   emulator already knows about are offered automatically.
   - The app only reads them: it decrypts the base game and applies the update's patch layer in
     memory, then keeps just the 8 `.rdb` files the merger needs (about 14 MB). It reads them again
     when the files change.
   - Prefer a RomFS dump? Switch to **RomFS dump folder** and pick the folder containing
     `asset/CharacterEditor.rdb` (Citron / Eden / yuzu: right-click the game → *Dump RomFS*).
3. Under **Output**, click your emulator (or pick a folder / SD card).
4. Install mods, order them, then click **Apply**.
5. Disable or remove the individual mods in your emulator's own mod list, so only the merged mod
   (`ACMM` by default) is active.

Run **Apply** again whenever you change mods or their order.

## How merging works

Age of Calamity looks up every asset by its KTID in the `.rdb` databases in `romfs/asset`. An asset can live inside the
packed `.rdb.bin` files, or as an *external* file `romfs/asset/data/0x<ktid>.file`, which is an `IDRK` header followed
by the raw data.

For each enabled mod, from highest to lowest priority:

| Mod content | What happens |
|---|---|
| `romfs/asset/data/0x????????.file` (raw, or already `IDRK`-wrapped) | The highest-priority version is re-wrapped with a header built from **your dump's** RDB entry, including the payload CRC32. That entry is switched to external/uncompressed in every RDB that lists the KTID. |
| `romfs/asset/*.rdb` | Not copied. The RDB is rebuilt from your dump, and only entries the mod **adds** (new KTIDs) are carried over, so mods made for older game versions don't break anything. |
| `romfs/asset/X.rdb.bin*` | That mod's `X.rdb` is used as the base for `X`, since its offsets point into the new `.bin`. |
| `exefs/*.pchtxt` | Parsed and combined into one patch per executable, with the Performance panel first. Writes to the same bytes keep the higher-priority one. |
| Anything else in `romfs/`, `exefs/` or `cheats/` | Copied as-is; the highest-priority mod wins. |

The writer reproduces the game's own external files byte for byte. `acmm check-dump <romfs>` verifies
this against your dump.

DLC assets are listed in the update's RDBs, so mods for DLC content merge like any other. The app shows which DLC pack a mod needs and warns when your game files don't include it. Assets that aren't part of your game version at all are reported and skipped.

## Command line

```
acmm                      # start the GUI
acmm list                 # list mods in the current profile
acmm install <zip|7z|rar|dir> # install a mod
acmm merge [--profile P]  # merge with the settings saved by the GUI
acmm check                # report problems with the enabled mods
acmm package <mod> [--out DIR] [--standalone]   # zip a mod for sharing
acmm check-dump <romfs>   # verify the RDB reader/writer against your dump
acmm extract-asset <ktid>... [--out DIR]   # extract original game assets
acmm game-files <xci|nsp>... [--keys prod.keys] [--out DIR]   # read the game from your dump files
```

## Data location

Installed mods, profiles and settings are stored in:

- Linux: `~/.local/share/acmm`
- Windows: `%APPDATA%\acmm`

Put an empty `portable.txt` next to the executable to store everything in `acmm-data/` beside it instead.
`ACMM_HOME` overrides both.

The app goes online for GameBanana (browsing, downloads, mod updates) and, at start, to ask GitHub whether a newer ACMM is out.

## Troubleshooting

- **A mod doesn't show up in the game.** Run **Tools → Check mods…** first: it finds assets your game version doesn't
  have, missing DLC and patches for another build. Then make sure the merged mod is the only one active in your emulator,
  and that you clicked **Apply** after your last change.
- **"…already contains a romfs/exefs that wasn't made by ACMM".** The output folder holds another mod. Import it into ACMM
  and move it away, or pick another folder or merged mod name. ACMM never deletes files it didn't write.
- **"…is the game or emulator running?"** A file of the previous merge is in use. Close the game and Apply again;
  the previous merge is still intact.
- **Apply runs out of space.** The new merge is built next to the old one, so it briefly needs room for both.
- **"Some of ACMM's files couldn't be read".** A settings, profile or mod file was damaged, for example by a power cut. ACMM
  keeps it as `….broken-1.json` in the data folder and starts a new one. Your mods' files aren't affected.
- **The game crashes or a mod looks wrong.** Turn off half of the mods and Apply, then keep halving the group that has the
  problem until one mod is left.

Asking for help? **Help → Copy report for a bug…** collects your version, mod list and the latest log, without your user
name or keys. Paste it into a [bug report](https://github.com/fgabe/ACMM/issues/new?template=bug.yml). The full log is `acmm.log` in the data folder.

## Building

```
npm install                      # also installs ui/ dependencies
npx tauri dev                    # run with hot reload
npx tauri build                  # release binary + AppImage/.deb (Linux) / installer (Windows)
npx tauri build --no-bundle      # release binary only (no AppImage or installer)
```

Needs Rust 1.93+, Node 20.19+, and on Linux `webkit2gtk-4.1` (Arch: `pacman -S webkit2gtk-4.1`,
Debian/Ubuntu: `libwebkit2gtk-4.1-dev`). Windows uses the WebView2 runtime that ships with Windows 10/11.

Layout: `crates/acmm-core` (merging and library logic), `src-tauri` (desktop app and CLI),
`ui` (Svelte 5 + TypeScript interface). GitHub Actions builds Linux and Windows packages on every push and
attaches them to a release when a `v*` tag is pushed.

## Credits

- [SolidLink95](https://github.com/SolidLink95/rdb_tool) for the original Age of Calamity mods merger, and for the
  [AoC datamining](https://github.com/SolidLink95/Age_of_Calamity_Datamining) work
- [Raytwo](https://github.com/Raytwo/rdb_tool) for rdb_tool, the RDB format and the KTID hash
- [Fl4sh](https://github.com/Fl4sh9174) for the 60 FPS, resolution and graphics patches the Performance panel is built on
  ([FPS](https://gamebanana.com/mods/505372), [resolution and graphics](https://gamebanana.com/mods/505375),
  [21:9](https://gamebanana.com/mods/505373)); the panel downloads them from GameBanana rather than shipping them
- TKMM / UKMM for the interface ideas

## License

[GPL-3.0](LICENSE). You can use, change and share ACMM; if you share a changed version, share its source too.
