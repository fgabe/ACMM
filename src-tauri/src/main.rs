#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod cli;
mod commands;
mod launcher;
mod report;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        std::process::exit(cli::run(&args));
    }

    // WebKitGTK's DMA-BUF renderer crashes on many Wayland + NVIDIA setups
    // ("Error 71 (Protocol error) dispatching to Wayland display").
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        // SAFETY: called before any other thread exists.
        unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
    }

    report::start();
    std::thread::spawn(acmm_core::mods::remove_leftovers);
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(commands::AppState::load())
        .setup(|app| {
            commands::start_index(app.handle().clone());
            commands::start_update_check(app.handle().clone());
            std::thread::spawn(launcher::refresh);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::get_log,
            commands::bug_report,
            commands::take_problems,
            commands::get_mod_details,
            commands::get_preview,
            commands::set_enabled,
            commands::move_mod,
            commands::cancel_changes,
            commands::profile_select,
            commands::profile_create,
            commands::profile_rename,
            commands::profile_delete,
            commands::prepare_install,
            commands::commit_install,
            commands::cancel_install,
            commands::import_folder,
            commands::remove_mod,
            commands::update_meta,
            commands::set_preview_image,
            commands::set_category,
            commands::set_option,
            commands::remove_option,
            commands::gb_list,
            commands::gb_page,
            commands::gb_install,
            commands::get_conflicts,
            commands::extract_assets,
            commands::check_mods,
            commands::export_profile,
            commands::check_one_mod,
            commands::package_mod,
            commands::export_profile_file,
            commands::import_preview,
            commands::import_profile,
            commands::import_and_disable,
            commands::set_part,
            commands::set_parts_mode,
            commands::emulator_info,
            commands::restore_emulator,
            commands::launcher_status,
            commands::install_launcher,
            commands::remove_launcher,
            commands::mod_asset_ids,
            commands::update_settings,
            commands::set_romfs,
            commands::detect_game_files,
            commands::set_game_files,
            commands::set_perf,
            commands::reindex,
            commands::detect_emulators,
            commands::detect_dumps,
            commands::detect_recomps,
            commands::set_recomp,
            commands::launch_recomp,
            commands::apply,
            commands::clear_output,
            commands::open_path,
            commands::open_url,
        ])
        .run(tauri::generate_context!())
        .expect("error while running ACMM");
}
