#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod commands;
mod icons;
mod login;
mod report;
mod tray;
mod update;
mod upkeep;
mod window;

use tauri::RunEvent;

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(tray::LastMenu::default())
        .manage(update::Available::default())
        .manage(upkeep::Links::default())
        .manage(commands::PendingProblem::default())
        .invoke_handler(tauri::generate_handler![
            commands::overview,
            commands::add_profile,
            commands::remove_profile,
            commands::space,
            commands::restore_removed,
            commands::free_space,
            commands::restore_profile,
            commands::open_profile,
            commands::set_link_handling,
            commands::set_language,
            commands::problem_report,
            commands::edit_profile,
            commands::health_check,
            commands::set_start_at_login,
            commands::set_profile_folders,
            commands::choose_folder,
            commands::reopen_profile,
            commands::sessions_to_carry,
            commands::back_up_profile,
            commands::start_over,
            commands::open_releases,
            commands::recover_links,
            commands::find_accounts,
            commands::plan_setup,
            commands::set_up,
            commands::set_terminal_command,
            commands::give_own_data_folder,
            commands::use_original,
            commands::sessions_to_copy,
            commands::open_windows_for_copy,
            commands::copy_sessions,
            commands::usage,
            commands::show_in_finder,
        ])
        .setup(|app| {
            tray::install(app)?;
            if let Err(problem) = actions::twiins().sync_terminal_commands() {
                eprintln!("Twiins could not update the terminal commands: {problem:#}");
            }
            if !std::env::args().any(|argument| argument == login::QUIET_START) {
                window::show_profiles(app.handle());
            }
            tray::keep_fresh(app.handle().clone());
            update::watch(app.handle().clone());
            upkeep::watch(app.handle().clone());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Twiins could not start");

    app.run(|app, event| match event {
        RunEvent::ExitRequested { api, code, .. } if code.is_none() => api.prevent_exit(),
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => window::show_profiles(app),
        _ => {}
    });
}
