//! What the profiles window can ask for.
use crate::actions::{self, twiins};
use crate::{icons, login, report, tray, window};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use twiins_core::i18n::{self, Texts, LANGUAGES};
use twiins_core::profile::Profile;
use twiins_core::{Carry, LeftBehind, NewProfile, ProfileStatus, SupportedApp};

#[derive(serde::Serialize)]
pub struct AppCard {
    #[serde(flatten)]
    app: SupportedApp,
    icon: Option<String>,
}

#[derive(serde::Serialize)]
pub struct Overview {
    profiles: Vec<ProfileStatus>,
    apps: Vec<AppCard>,
    links_on: bool,
    start_at_login: bool,
    texts: Texts,
    language: &'static str,
    language_setting: Option<String>,
    languages: [&'static str; 3],
    version: &'static str,
    releases_url: Option<String>,
    problem: Option<Problem>,
}

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const CLOSING_CHECKS: u32 = 50;
const CLOSING_CHECK_EVERY: Duration = Duration::from_millis(200);
const CHOOSE_FOLDER_SCRIPT: &str = "function run(argv){const app = Application.currentApplication(); app.includeStandardAdditions = true; app.activate(); return app.chooseFolder({withPrompt: argv[0], invisibles: true}).toString()}";

fn releases_url() -> Option<String> {
    (!REPOSITORY.is_empty()).then(|| format!("{REPOSITORY}/releases"))
}

/// What the window shows when something fails: a message in the user's language and a code for reports.
#[derive(serde::Serialize)]
pub struct Problem {
    code: &'static str,
    message: String,
}

/// Something that failed from the menu bar, waiting for the window to show it.
#[derive(Default)]
pub struct PendingProblem(Mutex<Option<Problem>>);

pub fn show_problem(handle: &AppHandle, error: anyhow::Error) {
    *handle.state::<PendingProblem>().0.lock().unwrap() = Some(explain(error));
    let for_main_thread = handle.clone();
    let _ = handle.run_on_main_thread(move || window::show_profiles(&for_main_thread));
}

fn explain(error: anyhow::Error) -> Problem {
    let texts = twiins().texts().unwrap_or_else(|_| i18n::texts("en"));
    let (code, message) = twiins_core::error::explain(&error, &texts);
    Problem { code, message }
}

#[tauri::command(async)]
pub fn overview(handle: AppHandle) -> Result<Overview, Problem> {
    let twiins = twiins();
    let apps = twiins.supported_apps().map_err(explain)?;
    Ok(Overview {
        profiles: twiins.profiles().map_err(explain)?,
        apps: apps.into_iter().map(|app| AppCard { icon: icons::data_url(&app), app }).collect(),
        links_on: twiins.links_come_to_twiins().unwrap_or(false),
        start_at_login: login::is_on(),
        texts: twiins.texts().map_err(explain)?,
        language: twiins.language().map_err(explain)?,
        language_setting: twiins.language_setting().map_err(explain)?,
        languages: LANGUAGES,
        version: env!("CARGO_PKG_VERSION"),
        releases_url: releases_url(),
        problem: handle.state::<PendingProblem>().0.lock().unwrap().take(),
    })
}

#[tauri::command(async)]
pub fn add_profile(
    handle: AppHandle,
    app_id: String,
    name: String,
    colour: String,
    keep_current: bool,
    data_dir: Option<PathBuf>,
    config_dir: Option<PathBuf>,
) -> Result<(), Problem> {
    let created = if keep_current {
        twiins().adopt(&app_id, &name, &colour)
    } else {
        twiins().add_profile(NewProfile {
            app: &app_id,
            name: &name,
            colour: &colour,
            existing_data_dir: data_dir,
            existing_config_dir: config_dir,
        })
    };
    created.map_err(explain)?;
    tray::refresh(&handle);
    Ok(())
}

#[tauri::command(async)]
pub fn remove_profile(handle: AppHandle, id: String) -> Result<Profile, Problem> {
    let removed = twiins().remove_profile(&id).map_err(explain)?;
    tray::refresh(&handle);
    Ok(removed)
}

#[tauri::command(async)]
pub fn space() -> Result<Vec<LeftBehind>, Problem> {
    twiins().space().map_err(explain)
}

#[tauri::command(async)]
pub fn restore_removed(handle: AppHandle, id: String) -> Result<Profile, Problem> {
    let restored = twiins().restore_removed(&id).map_err(explain)?;
    tray::refresh(&handle);
    Ok(restored)
}

#[tauri::command(async)]
pub fn free_space(id: String) -> Result<(), Problem> {
    twiins().free_space(&id).map_err(explain)
}

#[tauri::command(async)]
pub fn restore_profile(handle: AppHandle, profile: Profile) -> Result<(), Problem> {
    twiins().restore_profile(profile).map_err(explain)?;
    tray::refresh(&handle);
    Ok(())
}

#[tauri::command(async)]
pub fn open_profile(handle: AppHandle, id: String) -> Result<(), Problem> {
    actions::open_profile(&id).map_err(explain)?;
    tray::refresh(&handle);
    Ok(())
}

#[tauri::command(async)]
pub fn set_link_handling(handle: AppHandle, on: bool) -> Result<(), Problem> {
    actions::set_link_handling(&handle, on).map_err(explain)?;
    tray::refresh(&handle);
    Ok(())
}

#[tauri::command(async)]
pub fn set_language(handle: AppHandle, language: Option<String>) -> Result<(), Problem> {
    twiins().set_language(language).map_err(explain)?;
    tray::refresh(&handle);
    Ok(())
}

#[tauri::command(async)]
pub fn problem_report(code: String) -> String {
    report::build(&code)
}

#[tauri::command(async)]
pub fn edit_profile(handle: AppHandle, id: String, name: String, colour: String) -> Result<(), Problem> {
    twiins().edit_profile(&id, &name, &colour).map_err(explain)?;
    tray::refresh(&handle);
    Ok(())
}

#[tauri::command(async)]
pub fn health_check() -> Result<Vec<String>, Problem> {
    actions::health().map_err(explain)
}

#[tauri::command(async)]
pub fn set_start_at_login(on: bool) -> Result<(), Problem> {
    login::set(on).map_err(explain)
}

#[tauri::command(async)]
pub fn set_profile_folders(handle: AppHandle, id: String, data_dir: PathBuf, config_dir: Option<PathBuf>) -> Result<(), Problem> {
    twiins().set_folders(&id, data_dir, config_dir).map_err(explain)?;
    tray::refresh(&handle);
    Ok(())
}

#[tauri::command(async)]
pub fn choose_folder(prompt: String) -> Option<String> {
    let output = Command::new("/usr/bin/osascript").args(["-l", "JavaScript", "-e", CHOOSE_FOLDER_SCRIPT, &prompt]).output().ok()?;
    let folder = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (output.status.success() && !folder.is_empty()).then_some(folder)
}

#[tauri::command(async)]
pub fn sessions_to_carry(id: String) -> Result<Option<Carry>, Problem> {
    twiins().sessions_to_carry(&id).map_err(explain)
}

#[tauri::command(async)]
pub fn reopen_profile(handle: AppHandle, id: String) -> Result<(), Problem> {
    twiins().carry_sessions(&id).map_err(explain)?;
    if let Some(pid) = twiins().quit(&id).map_err(explain)? {
        for _ in 0..CLOSING_CHECKS {
            if twiins().has_ended(pid) {
                break;
            }
            std::thread::sleep(CLOSING_CHECK_EVERY);
        }
    }
    actions::open_profile(&id).map_err(explain)?;
    tray::refresh(&handle);
    Ok(())
}

#[tauri::command(async)]
pub fn back_up_profile(id: String, destination: PathBuf) -> Result<PathBuf, Problem> {
    twiins().back_up(&id, &destination).map_err(explain)
}

#[tauri::command(async)]
pub fn start_over(id: String) -> Result<(), Problem> {
    twiins().start_over(&id).map_err(explain)
}

#[tauri::command(async)]
pub fn open_releases() {
    if let Some(url) = releases_url() {
        let _ = Command::new("/usr/bin/open").arg(url).status();
    }
}
