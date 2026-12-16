//! A copy of an app that Twiins makes so an account gets its own name and icon in the Dock.
//! The installed app is never changed; the copy is rebuilt from it whenever it updates.
use crate::account::Account;
use crate::recipe::Recipe;
use crate::system::{InstalledApp, Process};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppCopy {
    pub app_path: PathBuf,
    pub bundle_id: String,
    pub display_name: String,
    pub colour: String,
    pub letter: String,
    pub source_version: Option<String>,
    /// How Twiins builds copies; a copy recorded with another layout is remade.
    #[serde(default)]
    pub layout: u32,
    /// What the copy starts with when opened from the Dock or Finder, without Twiins.
    #[serde(default)]
    pub launch_args: Vec<String>,
    #[serde(default)]
    pub launch_env: BTreeMap<String, String>,
}

/// The name of the script the copy starts with; it then runs the app's own executable.
pub const LAUNCHER: &str = "twiins-launch";

const LAYOUT: u32 = 2;
const RECORD: &str = "copy.json";
const KEYCHAIN_QUESTION: &str = "keychain-question";

fn folder(root: &Path, account_id: &str) -> PathBuf {
    root.join("apps").join(account_id)
}

/// The copy this account should open from, or `None` when it opens the installed app.
pub fn wanted(root: &Path, account: &Account, recipe: &Recipe, source: &InstalledApp, usual_data_dir: Option<&Path>) -> Option<AppCopy> {
    let on_usual_folder = account.adopted || usual_data_dir == Some(account.data_dir.as_path());
    if !recipe.isolation.own_icon_copy || on_usual_folder {
        return None;
    }
    let display_name = format!("{} {}", recipe.name, account.name);
    let (launch_args, launch_env) = crate::matching::launch_plan(account, recipe);
    Some(AppCopy {
        app_path: folder(root, &account.id).join(format!("{}.app", display_name.replace('/', "-"))),
        bundle_id: format!("dev.twiins.copy.{}.{}", recipe.id, account.id),
        letter: account.name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_default(),
        colour: account.colour.clone(),
        display_name,
        source_version: source.version.clone(),
        layout: LAYOUT,
        launch_args,
        launch_env,
    })
}

/// The copy last made for this account, if it is still on disk.
pub fn built(root: &Path, account_id: &str) -> Option<AppCopy> {
    let text = std::fs::read_to_string(folder(root, account_id).join(RECORD)).ok()?;
    let copy: AppCopy = serde_json::from_str(&text).ok()?;
    copy.app_path.is_dir().then_some(copy)
}

/// Whether a copy was ever made for this account, even one left unfinished.
pub fn was_made(root: &Path, account_id: &str) -> bool {
    folder(root, account_id).is_dir()
}

/// Leaves the account without a copy but due for one, as `was_made` reports.
pub fn expect(root: &Path, account_id: &str) -> Result<()> {
    let folder = folder(root, account_id);
    std::fs::create_dir_all(&folder).with_context(|| format!("creating {}", folder.display()))
}

fn staging_folder(root: &Path, account_id: &str) -> PathBuf {
    root.join("building").join(account_id)
}

/// The same copy at a place of its own, so the one in use stays whole while this one is built.
pub fn staged(root: &Path, account_id: &str, copy: &AppCopy) -> Result<AppCopy> {
    let staging = staging_folder(root, account_id);
    delete_folder(&staging)?;
    std::fs::create_dir_all(&staging).with_context(|| format!("creating {}", staging.display()))?;
    Ok(AppCopy { app_path: staging.join(copy.app_path.file_name().unwrap_or_default()), ..copy.clone() })
}

pub fn discard_staged(root: &Path, account_id: &str) -> Result<()> {
    delete_folder(&staging_folder(root, account_id))
}

fn bundle_in(folder: &Path) -> Option<PathBuf> {
    std::fs::read_dir(folder).ok()?.flatten().map(|entry| entry.path()).find(|path| path.extension().is_some_and(|e| e == "app"))
}

/// Puts the staged copy in place. The bundle's folder is kept, even under a new name, because the Dock follows that folder.
/// The record goes first and comes back last, so an interrupted change is redone.
pub fn install(root: &Path, account_id: &str, staged: &AppCopy, copy: &AppCopy) -> Result<()> {
    let home = folder(root, account_id);
    std::fs::create_dir_all(&home)?;
    let record = home.join(RECORD);
    if record.exists() {
        std::fs::remove_file(&record)?;
    }
    match bundle_in(&home) {
        None => std::fs::rename(&staged.app_path, &copy.app_path)?,
        Some(current) => {
            std::fs::rename(&current, &copy.app_path)?;
            let contents = copy.app_path.join("Contents");
            if contents.exists() {
                std::fs::rename(&contents, staging_folder(root, account_id).join("replaced"))?;
            }
            std::fs::rename(staged.app_path.join("Contents"), &contents)?;
        }
    }
    std::fs::write(home.join(KEYCHAIN_QUESTION), "")?;
    std::fs::write(&record, serde_json::to_string_pretty(copy)?).with_context(|| format!("recording the copy for {account_id}"))?;
    discard_staged(root, account_id)
}

/// True once after each new copy: it still has to ask for the app's saved sign-in.
pub fn take_keychain_question(root: &Path, account_id: &str) -> bool {
    std::fs::remove_file(folder(root, account_id).join(KEYCHAIN_QUESTION)).is_ok()
}

fn delete_folder(folder: &Path) -> Result<()> {
    if folder.exists() {
        std::fs::remove_dir_all(folder).with_context(|| format!("deleting {}", folder.display()))?;
    }
    Ok(())
}

pub fn remove(root: &Path, account_id: &str) -> Result<()> {
    delete_folder(&folder(root, account_id))
}

/// Whether any process runs from the account's copy, its launcher script included.
pub fn in_use(root: &Path, account_id: &str, processes: &[Process]) -> bool {
    let prefix = format!("{}/", folder(root, account_id).display());
    processes.iter().any(|process| process.command.contains(&prefix))
}

/// Deletes copies left by removed accounts once nothing runs from them.
pub fn remove_unused(root: &Path, account_ids: &[&str], processes: &[Process]) -> Result<()> {
    let Ok(entries) = std::fs::read_dir(root.join("apps")) else { return Ok(()) };
    for entry in entries.flatten() {
        let id = entry.file_name().to_string_lossy().into_owned();
        if !account_ids.contains(&id.as_str()) && !in_use(root, &id, processes) {
            remove(root, &id)?;
        }
    }
    Ok(())
}

fn shell_quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// The script that opens the app's `executable` with the copy's account folders.
pub fn launcher(copy: &AppCopy, executable: &str) -> String {
    let exports: String = copy.launch_env.iter().map(|(name, value)| format!("export {name}={}\n", shell_quoted(value))).collect();
    let args: String = copy.launch_args.iter().map(|arg| format!(" {}", shell_quoted(arg))).collect();
    format!("#!/bin/sh\n{exports}exec \"${{0%/*}}/{executable}\"{args} \"$@\"\n")
}

pub fn as_app(copy: &AppCopy, source: &InstalledApp) -> InstalledApp {
    InstalledApp {
        bundle_id: copy.bundle_id.clone(),
        name: copy.display_name.clone(),
        path: copy.app_path.clone(),
        executable: copy.app_path.join("Contents/MacOS").join(source.executable.file_name().unwrap_or_default()),
        version: copy.source_version.clone(),
        electron: source.electron,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_launcher_starts_the_app_with_the_accounts_folders_and_passes_the_rest_on() {
        let copy = AppCopy {
            app_path: "/x/Claude acme.app".into(),
            bundle_id: "dev.twiins.copy.claude.acme".into(),
            display_name: "Claude acme".into(),
            colour: "orange".into(),
            letter: "A".into(),
            source_version: None,
            layout: LAYOUT,
            launch_args: vec!["--user-data-dir=/Users/a/Library/Application Support/Claude-acme".into()],
            launch_env: [("CLAUDE_CONFIG_DIR".to_string(), "/Users/a/.claude-it's".to_string())].into(),
        };

        assert_eq!(
            launcher(&copy, "Claude"),
            "#!/bin/sh\nexport CLAUDE_CONFIG_DIR='/Users/a/.claude-it'\\''s'\nexec \"${0%/*}/Claude\" '--user-data-dir=/Users/a/Library/Application Support/Claude-acme' \"$@\"\n"
        );
    }
}
