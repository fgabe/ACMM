//! Command-line mode, for scripting and for checking a dump without the GUI.

use acmm_core::{config, index::GameIndex, merger, mods, rdb};

const HELP: &str = "\
ACMM (Age of Calamity Mod Manager) - mod merger for Hyrule Warriors: Age of Calamity

Usage: acmm [COMMAND]

Without a command the graphical interface starts.

Commands:
  list                         List installed mods in the current profile
  install <zip|7z|rar|folder>  Install a mod (first option if there are several)
  merge [--profile NAME]       Merge enabled mods into the configured output folder
  check                        Report problems with the enabled mods and setup
  package <mod> [--out DIR] [--standalone]
                               Zip a mod (name or id) for sharing; --standalone adds a ready-to-play zip
  check-dump <romfs>           Verify every RDB in a game dump parses and re-saves identically
  extract-asset <ktid>... [--out DIR]
                               Extract original game assets (from your configured game files)
  game-files <xci|nsp>... [--keys prod.keys] [--out DIR]
                               Read the game straight from .xci/.nsp files and extract its RDBs
  help                         Show this help
";

#[cfg(windows)]
unsafe extern "system" {
    fn AttachConsole(process_id: u32) -> i32;
}

pub fn run(args: &[String]) -> i32 {
    // Release builds on Windows have no console of their own; borrow the parent's.
    #[cfg(windows)]
    unsafe {
        AttachConsole(u32::MAX);
    }
    let result = match args[0].as_str() {
        // Going on with a default load order could replace a good merge.
        "list" | "install" | "merge" | "check" | "package" if !config::damaged_files().is_empty() => Err(anyhow::anyhow!(
            "these files can't be read:\n{}\nOpen ACMM: it keeps a copy of them and starts new ones.",
            config::damaged_files().iter().map(|p| format!("  {}", p.display())).collect::<Vec<_>>().join("\n")
        )),
        "list" => list(),
        "install" => install(args.get(1)),
        // Anything else is a mistake that would merge the wrong profile.
        "merge" => match &args[1..] {
            [] => merge(None),
            [flag, name] if flag == "--profile" => merge(Some(name)),
            _ => Err(anyhow::anyhow!("usage: acmm merge [--profile NAME]")),
        },
        "check-dump" => check_dump(args.get(1)),
        "check" => check(),
        "package" => package(&args[1..]),
        "game-files" => game_files(&args[1..]),
        "extract-asset" => extract_asset(&args[1..]),
        "help" | "-h" | "--help" => {
            print!("{HELP}");
            Ok(())
        }
        other => Err(anyhow::anyhow!("unknown command '{other}'\n\n{HELP}")),
    };
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("Error: {e:#}");
            1
        }
    }
}

fn library_in_profile(settings: &config::Settings, profile: &str) -> anyhow::Result<Vec<(mods::InstalledMod, bool)>> {
    let mut library = mods::load_library();
    let mut profiles = config::Profiles::load();
    let ids: Vec<String> = library.iter().map(|m| m.id.clone()).collect();
    profiles.sync(&ids, &settings.current_profile);
    let order = profiles
        .profiles
        .get(profile)
        .ok_or_else(|| anyhow::anyhow!("no profile named '{profile}'"))?
        .clone();
    let mut out = Vec::new();
    for pm in order {
        if let Some(pos) = library.iter().position(|m| m.id == pm.id) {
            out.push((library.swap_remove(pos), pm.enabled));
        }
    }
    Ok(out)
}

fn list() -> anyhow::Result<()> {
    let settings = config::Settings::load();
    println!("Profile: {}  (priority 0 wins conflicts)", settings.current_profile);
    for (i, (m, enabled)) in library_in_profile(&settings, &settings.current_profile)?.iter().enumerate() {
        println!(
            "{:>3}. [{}] {}  ({} assets, {} files)",
            i,
            if *enabled { "x" } else { " " },
            m.meta.name,
            m.contents.data.len(),
            m.contents.files.len() + m.contents.rdbs.len()
        );
    }
    Ok(())
}

fn install(path: Option<&String>) -> anyhow::Result<()> {
    let path = path.ok_or_else(|| anyhow::anyhow!("install needs a path"))?;
    let prepared = mods::prepare_install(std::path::Path::new(path))?;
    if prepared.candidates.len() > 1 {
        println!("Found {} options, installing the first one:", prepared.candidates.len());
        for c in &prepared.candidates {
            println!("  - {}", c.label);
        }
    }
    let id = mods::commit_install(&prepared, &[0], prepared.meta.clone(), mods::InstallTarget::New, None)?;
    println!("Installed '{}' as {id}", prepared.meta.name);
    Ok(())
}

fn merge(profile: Option<&String>) -> anyhow::Result<()> {
    let mut settings = config::Settings::load();
    let romfs = settings.romfs.clone().ok_or_else(|| anyhow::anyhow!("set the game dump folder in the GUI first"))?;
    let output = settings.merged_output().ok_or_else(|| anyhow::anyhow!("set the output folder in the GUI first"))?;
    let profile = profile.cloned().unwrap_or(settings.current_profile.clone());
    let library = library_in_profile(&settings, &profile)?;
    let order = library.iter().map(|(m, enabled)| config::ProfileMod { id: m.id.clone(), enabled: *enabled }).collect();
    let options = library.iter().map(|(m, _)| (m.id.clone(), m.meta.selection())).collect();
    let mods: Vec<_> = library.into_iter().filter(|(_, e)| *e).map(|(m, _)| m).collect();
    let index = GameIndex::load_or_build(&romfs, false, &mut |s| println!("{s}"))?;

    let (tx, rx) = crossbeam_channel::unbounded();
    // Cataclysm Era has its own FPS and resolution settings, so the panel is for emulators only.
    let perf = if settings.target_mode == Some(config::TargetMode::Recomp) {
        Default::default()
    } else {
        acmm_core::perf::generate(&settings.perf, config::atmosphere_root(&output).is_some(), &mut |s| println!("{s}"))?
    };
    let stamps = mods.iter().map(|m| m.meta.stamp(&m.id)).collect();
    settings.applied_output = Some(output.clone());
    let job = merger::MergeJob { index, output, mods, perf };
    let handle = std::thread::spawn(move || merger::run(job, tx));
    let mut ok = false;
    for ev in rx {
        match ev {
            merger::Event::Log(level, msg) => match level {
                merger::Level::Warn => eprintln!("warning: {msg}"),
                merger::Level::Error => eprintln!("error: {msg}"),
                _ => println!("{msg}"),
            },
            merger::Event::Progress(..) => {}
            merger::Event::Done(r) => ok = r.is_ok(),
        }
    }
    let _ = handle.join();
    anyhow::ensure!(ok, "merge failed");
    // The same steps as the app's Apply, so it knows what the output holds.
    if settings.target_mode == Some(config::TargetMode::Recomp)
        && let Some(root) = &settings.recomp_dir
        && let Err(e) = acmm_core::recomp::sync_ini_mods(root, &settings.merged_name)
    {
        eprintln!("warning: could not update Cataclysm Era's settings: {e:#}");
    }
    let mut profiles = config::Profiles::load();
    profiles.applied.insert(profile.clone(), order);
    profiles.applied_selection.insert(profile, options);
    profiles.output = Some(stamps);
    profiles.save()?;
    settings.applied_perf = Some(settings.perf.clone());
    settings.save()
}

fn check_dump(path: Option<&String>) -> anyhow::Result<()> {
    let path = path.ok_or_else(|| anyhow::anyhow!("check-dump needs the romfs path"))?;
    let romfs = config::resolve_romfs(std::path::Path::new(path))
        .ok_or_else(|| anyhow::anyhow!("{path} doesn't look like an Age of Calamity romfs (no asset/CharacterEditor.rdb)"))?;
    let asset = romfs.join("asset");
    let mut failures = 0;
    let mut by_ktid = std::collections::HashMap::new();
    let mut names: Vec<_> = std::fs::read_dir(&asset)?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.to_lowercase().ends_with(".rdb"))
        .collect();
    names.sort();
    for name in &names {
        let bytes = std::fs::read(asset.join(name))?;
        match rdb::Rdb::parse(&bytes) {
            Ok(r) => {
                let same = r.to_bytes() == bytes;
                let ext = r.entries.iter().filter(|e| e.is_external()).count();
                println!("{name:<28} {:>6} entries ({ext} external)  round-trip: {}", r.entries.len(), if same { "OK" } else { "DIFFERENT" });
                failures += usize::from(!same);
                for e in r.entries {
                    by_ktid.insert(e.file_ktid, e);
                }
            }
            Err(e) => {
                println!("{name:<28} FAILED: {e:#}");
                failures += 1;
            }
        }
    }

    // The game's own external files must equal what we would generate from their entries.
    let (mut checked, mut mismatched) = (0, 0);
    if let Ok(rd) = std::fs::read_dir(asset.join("data")) {
        for f in rd.flatten() {
            let Some(k) = acmm_core::ktid::Ktid::from_file_name(&f.path()) else { continue };
            let Some(entry) = by_ktid.get(&k) else { continue };
            let bytes = std::fs::read(f.path())?;
            let Ok(Some(raw)) = rdb::unwrap_idrk(&bytes) else {
                mismatched += 1;
                continue;
            };
            let mut e = entry.clone();
            e.make_external(raw.len() as u64);
            checked += 1;
            if e.build_idrk_file(raw) != bytes || &e != entry {
                mismatched += 1;
                if mismatched <= 3 {
                    let built = e.build_idrk_file(raw);
                    let at = built.iter().zip(&bytes).position(|(a, b)| a != b);
                    println!(
                        "external file {k} differs from what the merger would write (entry same: {}, first diff at {at:x?}, len {} vs {})",
                        &e == entry,
                        built.len(),
                        bytes.len()
                    );
                }
            }
        }
    }
    println!("External files rebuilt identically: {}/{}", checked - mismatched.min(checked), checked);
    if failures > 0 || mismatched > 0 {
        anyhow::bail!("{failures} RDB problem(s), {mismatched} external file mismatch(es)");
    }
    println!("Dump looks good.");
    Ok(())
}

fn game_files(args: &[String]) -> anyhow::Result<()> {
    use acmm_core::nx;
    let mut paths = Vec::new();
    let mut keys = None;
    let mut out = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--keys" => keys = it.next().map(std::path::PathBuf::from),
            "--out" => out = it.next().map(std::path::PathBuf::from),
            p => paths.push(std::path::PathBuf::from(p)),
        }
    }
    anyhow::ensure!(!paths.is_empty(), "game-files needs at least one .xci or .nsp");
    let keys_path = keys.or_else(|| nx::find_prod_keys().into_iter().next()).ok_or_else(|| anyhow::anyhow!("no prod.keys found; pass --keys"))?;
    println!("Keys: {}", keys_path.display());
    let game = nx::GameFiles::open(&paths, &nx::Keys::load(&keys_path)?)?;
    for n in &game.ncas {
        println!(
            "  {:016X} {:?}{} {}",
            n.title_id,
            n.content_type,
            if n.is_patch() { " (update patch)" } else { "" },
            if n.has_key() { "" } else { "[no key]" }
        );
    }
    println!("Version: {}", game.display_version().unwrap_or_else(|| "?".into()));
    println!("Executable build id: {}", game.main_build_id().unwrap_or_else(|e| format!("? ({e:#})")));
    println!("DLC packs: {:?}", game.dlc_packs());
    if let Some(dest) = out {
        let x = nx::extract_rdbs(&game, &dest, &mut |m| println!("{m}"))?;
        println!("Extracted {} RDB files to {}", x.rdbs, x.romfs.display());
    }
    Ok(())
}

fn extract_asset(args: &[String]) -> anyhow::Result<()> {
    use acmm_core::{assets, ktid::Ktid};
    let mut out = std::path::PathBuf::from(".");
    let mut ktids = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--out" {
            out = it.next().map(std::path::PathBuf::from).ok_or_else(|| anyhow::anyhow!("--out needs a folder"))?;
        } else {
            ktids.push(Ktid::from_file_name(std::path::Path::new(&format!("{a}.file"))).ok_or_else(|| anyhow::anyhow!("{a} isn't a KTID like 0x0041f7cb"))?);
        }
    }
    anyhow::ensure!(!ktids.is_empty(), "extract-asset needs at least one KTID");
    let settings = config::Settings::load();
    let romfs = settings.romfs.clone().ok_or_else(|| anyhow::anyhow!("set the game files in the GUI first"))?;
    let index = GameIndex::load_or_build(&romfs, false, &mut |s| println!("{s}"))?;
    let game = assets::GameData::open(&settings)?;
    let mut ok = Vec::new();
    for (k, r) in assets::extract_many(&game, &index, &ktids) {
        match r {
            Ok(a) => {
                println!("{k}: {} bytes ({}, from {})", a.data.len(), a.extension(), a.rdb);
                ok.push(a);
            }
            Err(e) => eprintln!("{k}: {e:#}"),
        }
    }
    for p in assets::write_assets(&ok, &out)? {
        println!("wrote {}", p.display());
    }
    Ok(())
}

fn check() -> anyhow::Result<()> {
    let settings = config::Settings::load();
    let index = settings.romfs.as_ref().and_then(|r| GameIndex::load_or_build(r, false, &mut |s| println!("{s}")).ok());
    let mods: Vec<_> = library_in_profile(&settings, &settings.current_profile)?.into_iter().filter(|(_, e)| *e).map(|(m, _)| m).collect();
    let refs: Vec<&mods::InstalledMod> = mods.iter().collect();
    let output = settings.merged_output();
    let issues = acmm_core::check::check(&acmm_core::check::CheckInput {
        index: index.as_ref(),
        game: settings.game_source.as_ref(),
        romfs: settings.romfs.as_deref(),
        mods: &refs,
        output: output.as_deref(),
        perf_on: settings.perf.enabled,
        perf_fps60: settings.perf.enabled && settings.perf.fps60,
        target_mode: settings.target_mode,
        recomp_dir: settings.recomp_dir.as_deref(),
    });
    if issues.is_empty() {
        println!("No problems found.");
    }
    for i in issues {
        println!("[{:?}] {}{}: {}", i.severity, i.mod_name.map(|n| format!("{n} — ")).unwrap_or_default(), i.title, i.detail);
    }
    Ok(())
}

fn package(args: &[String]) -> anyhow::Result<()> {
    let mut out = std::path::PathBuf::from(".");
    let mut standalone = false;
    let mut name = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out" => out = it.next().map(std::path::PathBuf::from).ok_or_else(|| anyhow::anyhow!("--out needs a folder"))?,
            "--standalone" => standalone = true,
            n => name = Some(n.to_string()),
        }
    }
    let name = name.ok_or_else(|| anyhow::anyhow!("package needs a mod name or id"))?;
    let m = mods::load_library()
        .into_iter()
        .find(|m| m.id == name || m.meta.name.eq_ignore_ascii_case(&name))
        .ok_or_else(|| anyhow::anyhow!("no installed mod called {name}"))?;
    let merged = if standalone {
        let settings = config::Settings::load();
        let romfs = settings.romfs.clone().ok_or_else(|| anyhow::anyhow!("set the game files in the GUI first"))?;
        let index = GameIndex::load_or_build(&romfs, false, &mut |s| println!("{s}"))?;
        let tmp = config::cache_dir().join("package-cli");
        let _ = std::fs::remove_dir_all(&tmp);
        let (tx, rx) = crossbeam_channel::unbounded();
        merger::run(merger::MergeJob { index, output: tmp.clone(), mods: vec![m.clone()], perf: Vec::new() }, tx);
        if let Some(merger::Event::Done(Err(e))) = rx.iter().find(|e| matches!(e, merger::Event::Done(_))) {
            anyhow::bail!("merge failed: {e}");
        }
        Some(tmp)
    } else {
        None
    };
    let r = acmm_core::package::package(&m, &out, merged.as_deref())?;
    if let Some(t) = merged {
        let _ = std::fs::remove_dir_all(t);
    }
    println!("wrote {} ({} files, {} bytes)", r.zip.display(), r.files, r.bytes);
    if let Some(s) = r.standalone {
        println!("wrote {}", s.display());
    }
    Ok(())
}
