//! What the window can ask for.
use crate::actions::{self, twiins};
use crate::upkeep::Links;
use crate::{login, report, tray, window};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use twiins_core::i18n::{self, Texts, LANGUAGES};
use twiins_core::account::Account;
use twiins_core::setup::{RequestedAccount, PlannedAccount};
use twiins_core::transfer::{CopiedSessions, OpenWindows, SessionCopy};
use twiins_core::{Carry, LeftBehind, LinksState, NewAccount, AccountStatus, Usage};

#[derive(serde::Serialize)]
pub struct Overview {
    accounts: Vec<AccountStatus>,
    links: LinksState,
    home: Option<PathBuf>,
    start_at_login: bool,
    texts: Texts,
    language: &'static str,
    language_setting: Option<String>,
    languages: [&'static str; 3],
    version: &'static str,
    /// Names a build made to be tried before its release.
    build: Option<&'static str>,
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
    let _ = handle.run_on_main_thread(move || window::show(&for_main_thread));
}

fn explain(error: anyhow::Error) -> Problem {
    let texts = twiins().texts().unwrap_or_else(|_| i18n::texts("en"));
    let (code, message) = twiins_core::error::explain(&error, &texts);
    Problem { code, message }
}

#[tauri::command(async)]
pub fn overview(handle: AppHandle) -> Result<Overview, Problem> {
    let twiins = twiins();
    Ok(Overview {
        accounts: twiins.accounts().map_err(explain)?,
        links: twiins.links_state(&handle.state::<Links>().0.lock().unwrap()).unwrap_or(LinksState::Taken),
        home: std::env::var_os("HOME").map(PathBuf::from),
        start_at_login: login::is_on(),
        texts: twiins.texts().map_err(explain)?,
        language: twiins.language().map_err(explain)?,
        language_setting: twiins.language_setting().map_err(explain)?,
        languages: LANGUAGES,
        version: env!("CARGO_PKG_VERSION"),
        build: option_env!("TWIINS_BUILD"),
        releases_url: releases_url(),
        problem: handle.state::<PendingProblem>().0.lock().unwrap().take(),
    })
}

#[tauri::command(async)]
pub fn add_account(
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
        twiins().add_account(NewAccount {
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
pub fn remove_account(handle: AppHandle, id: String) -> Result<Account, Problem> {
    let removed = twiins().remove_account(&id).map_err(explain)?;
    tray::refresh(&handle);
    Ok(removed)
}

#[tauri::command(async)]
pub fn space() -> Result<Vec<LeftBehind>, Problem> {
    twiins().space().map_err(explain)
}

#[tauri::command(async)]
pub fn restore_removed(handle: AppHandle, id: String) -> Result<Account, Problem> {
    let restored = twiins().restore_removed(&id).map_err(explain)?;
    tray::refresh(&handle);
    Ok(restored)
}

#[tauri::command(async)]
pub fn free_space(id: String) -> Result<(), Problem> {
    twiins().free_space(&id).map_err(explain)
}

#[tauri::command(async)]
pub fn restore_account(handle: AppHandle, account: Account) -> Result<(), Problem> {
    twiins().restore_account(account).map_err(explain)?;
    tray::refresh(&handle);
    Ok(())
}

#[tauri::command(async)]
pub fn open_account(handle: AppHandle, id: String) -> Result<(), Problem> {
    actions::open_account(&id).map_err(explain)?;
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
pub fn edit_account(handle: AppHandle, id: String, name: String, colour: String) -> Result<(), Problem> {
    twiins().edit_account(&id, &name, &colour).map_err(explain)?;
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
pub fn set_account_folders(handle: AppHandle, id: String, data_dir: PathBuf, config_dir: Option<PathBuf>) -> Result<(), Problem> {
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
pub fn reopen_account(handle: AppHandle, id: String) -> Result<(), Problem> {
    twiins().carry_sessions(&id).map_err(explain)?;
    if let Some(pid) = twiins().quit(&id).map_err(explain)? {
        for _ in 0..CLOSING_CHECKS {
            if twiins().has_ended(pid) {
                break;
            }
            std::thread::sleep(CLOSING_CHECK_EVERY);
        }
    }
    actions::open_account(&id).map_err(explain)?;
    tray::refresh(&handle);
    Ok(())
}

#[tauri::command(async)]
pub fn back_up_account(id: String, destination: PathBuf) -> Result<PathBuf, Problem> {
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

#[tauri::command(async)]
pub fn recover_links(handle: AppHandle) -> Result<(), Problem> {
    twiins().recover_links(&mut handle.state::<Links>().0.lock().unwrap()).map_err(explain)?;
    tray::refresh(&handle);
    Ok(())
}

#[derive(serde::Serialize)]
pub struct Found {
    sign_ins: Vec<FoundSignIn>,
    folders: Vec<FoundFolder>,
    unreadable: usize,
    original: Option<String>,
}

#[derive(serde::Serialize)]
pub struct FoundSignIn {
    id: String,
    signed_in: bool,
    account: Option<String>,
    settings_folder: Option<PathBuf>,
    sessions: Vec<FoundSession>,
}

#[derive(serde::Serialize)]
pub struct FoundSession {
    title: String,
    last_used: Option<u64>,
}

/// A settings folder beside the usual one that no account uses yet.
#[derive(serde::Serialize)]
pub struct FoundFolder {
    path: PathBuf,
    name: String,
    conversations: usize,
    last_used: Option<u64>,
}

#[tauri::command(async)]
pub fn find_accounts(app_id: String) -> Result<Found, Problem> {
    let found = twiins().discover(&app_id).map_err(explain)?;
    let session = |session: twiins_core::discovery::Session| FoundSession { title: session.title, last_used: session.last_used };
    Ok(Found {
        unreadable: found.unreadable.len(),
        original: found.original,
        sign_ins: found
            .sign_ins
            .into_iter()
            .map(|sign_in| FoundSignIn {
                id: sign_in.id,
                signed_in: sign_in.signed_in,
                account: sign_in.account,
                settings_folder: sign_in.settings_folder,
                sessions: sign_in.sessions.into_iter().map(session).collect(),
            })
            .collect(),
        folders: found
            .settings_folders
            .into_iter()
            .filter(|folder| folder.account.is_none())
            .filter_map(|folder| {
                Some(FoundFolder { name: folder.suggested_name?, path: folder.path, conversations: folder.conversations.len(), last_used: folder.last_used })
            })
            .collect(),
    })
}

#[tauri::command(async)]
pub fn plan_setup(accounts: Vec<RequestedAccount>) -> Result<Vec<PlannedAccount>, Problem> {
    twiins().plan_setup(&accounts).map_err(explain)
}

#[tauri::command(async)]
pub fn set_up(handle: AppHandle, accounts: Vec<RequestedAccount>) -> Result<Vec<Account>, Problem> {
    let made = twiins().set_up(&accounts).map_err(explain)?;
    tray::refresh(&handle);
    Ok(made)
}

#[tauri::command(async)]
pub fn set_terminal_command(id: String, on: bool) -> Result<(), Problem> {
    twiins().set_terminal_command(&id, on).map_err(explain)
}

#[tauri::command(async)]
pub fn give_own_data_folder(handle: AppHandle, id: String) -> Result<(), Problem> {
    twiins().give_own_data_folder(&id).map_err(explain)?;
    tray::refresh(&handle);
    Ok(())
}

#[tauri::command(async)]
pub fn use_original(handle: AppHandle, id: String) -> Result<(), Problem> {
    twiins().use_original(&id).map_err(explain)?;
    tray::refresh(&handle);
    Ok(())
}

#[tauri::command(async)]
pub fn sessions_to_copy(id: String) -> Result<SessionCopy, Problem> {
    twiins().sessions_to_copy(&id).map_err(explain)
}

#[tauri::command(async)]
pub fn open_windows_for_copy(id: String) -> Result<OpenWindows, Problem> {
    twiins().open_windows_for_copy(&id).map_err(explain)
}

#[tauri::command(async)]
pub fn copy_sessions(id: String, records: Vec<PathBuf>) -> Result<CopiedSessions, Problem> {
    twiins().copy_sessions(&id, &records).map_err(explain)
}

#[tauri::command(async)]
pub fn usage(id: String) -> Result<Usage, Problem> {
    twiins().usage(&id).map_err(explain)
}

#[tauri::command(async)]
pub fn show_in_finder(id: String) -> Result<(), Problem> {
    let accounts = twiins().accounts().map_err(explain)?;
    if let Some(status) = accounts.iter().find(|status| status.account.id == id) {
        let folders = std::iter::once(&status.account.data_dir).chain(&status.account.config_dir).filter(|folder| folder.exists());
        let _ = Command::new("/usr/bin/open").arg("-R").args(folders).status();
    }
    Ok(())
}
