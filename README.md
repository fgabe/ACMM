# AoC Mod Manager

A mod manager and merger for **Hyrule Warriors: Age of Calamity** (Switch), in the spirit of TKMM/UKMM.
It runs on Windows and Linux (Tauri app, with a command-line mode in the same executable).

Normally only one Age of Calamity mod that touches a given `.rdb` file can be active, because each mod ships its own
patched `CharacterEditor.rdb`, `RRPreview.rdb` and so on, and the last one loaded wins. This tool rebuilds those
RDB files from **your own game dump** and merges every enabled mod into one mod folder that the game or emulator loads.

## Features

- Browse Age of Calamity mods on GameBanana in the app: screenshots, descriptions, one-click install
  (MD5-checked downloads) and update notifications
- Install mods from `.zip`, `.7z` or folders, or drag and drop them onto the window
- Mod options: downloads with several variants (720p / 1080p / 1440p…) install as one mod whose active
  option you can switch, and GameBanana updates replace the matching option in place
- Imports mods already sitting in your emulator's mod folder
- Performance panel: 60 FPS, any docked resolution (incl. 21:9) and graphics quality presets, built on
  Fl4sh_#9174's patches (downloaded from GameBanana when needed, never bundled)
- Executable patches (`exefs/*.pchtxt`) from several mods are combined per executable instead of
  overwriting each other; clashing writes are reported
- Priority ordering by drag and drop (higher in the list wins), enable/disable toggles
- Profiles (separate load orders and enabled sets)
- Conflicts view showing which mod wins each overlapping asset or file
- Pre-apply check: assets not in your game version, missing DLC, executable patches for another build,
  packed data without its RDB, and other mods your emulator would load next to the merged one
- Per-mod details: which RDBs it patches, which DLC it needs, assets not in your game version, preview image and info
- One-click **Apply** into Ryujinx, yuzu, Suyu, Sudachi, Torzu, Eden or Citron, a custom folder,
  or an Atmosphere SD card (`atmosphere/contents/01002B00111A2000`)
- Safe output: only files written by the last merge are ever removed (tracked in `.aocmm-manifest.json`)
- Extract original game assets by id (decompressed, from the base game, update or DLC), or the originals of
  everything a mod replaces; optionally re-insert them unchanged as a test mod to check the merger in-game
- Command-line mode for scripting

## Setup

1. Start AoC Mod Manager and open **Settings → Game files**.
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
   (`000_AOC_MERGED_MODS` by default) is active.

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

The writer reproduces the game's own external files byte for byte. `aoc-mod-manager check-dump <romfs>` verifies
this against your dump.

DLC assets are listed in the update's RDBs, so mods for DLC content merge like any other. The app shows which DLC pack a mod needs and warns when your game files don't include it. Assets that aren't part of your game version at all are reported and skipped.

## Command line

```
aoc-mod-manager                      # start the GUI
aoc-mod-manager list                 # list mods in the current profile
aoc-mod-manager install <zip|7z|dir> # install a mod
aoc-mod-manager merge [--profile P]  # merge with the settings saved by the GUI
aoc-mod-manager check                # report problems with the enabled mods
aoc-mod-manager check-dump <romfs>   # verify the RDB reader/writer against your dump
aoc-mod-manager extract-asset <ktid>... [--out DIR]   # extract original game assets
aoc-mod-manager game-files <xci|nsp>... [--keys prod.keys] [--out DIR]   # read the game from your dump files
```

## Data location

Installed mods, profiles and settings are stored in:

- Linux: `~/.local/share/aoc-mod-manager`
- Windows: `%APPDATA%\aoc-mod-manager`

Put an empty `portable.txt` next to the executable to store everything in `aocmm-data/` beside it instead.
`AOCMM_HOME` overrides both.

## Building

```
npm install          # also installs ui/ dependencies
npx tauri dev        # run with hot reload
npx tauri build      # release binary + AppImage/.deb (Linux) or installer (Windows)
```

Needs Rust 1.85+, Node 20+, and on Linux `webkit2gtk-4.1` (Arch: `pacman -S webkit2gtk-4.1`,
Debian/Ubuntu: `libwebkit2gtk-4.1-dev`). Windows uses the WebView2 runtime that ships with Windows 10/11.

Layout: `crates/aocmm-core` (merging and library logic), `src-tauri` (desktop app and CLI),
`ui` (Svelte 5 + TypeScript interface). GitHub Actions builds Linux and Windows packages on every push and
attaches them to a release when a `v*` tag is pushed.

## Credits

- [SolidLink95](https://github.com/SolidLink95/rdb_tool) for the original Age of Calamity mods merger, and for the
  [AoC datamining](https://github.com/SolidLink95/Age_of_Calamity_Datamining) work
- [Raytwo](https://github.com/Raytwo/rdb_tool) for rdb_tool, the RDB format and the KTID hash
- TKMM / UKMM for the interface ideas
