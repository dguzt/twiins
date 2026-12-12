//! A copy of an app that Twiins makes so a profile gets its own name and icon in the Dock.
//! The installed app is never changed; the copy is rebuilt from it whenever it updates.
use crate::profile::Profile;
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

fn folder(root: &Path, profile_id: &str) -> PathBuf {
    root.join("apps").join(profile_id)
}

/// The copy this profile should open from, or `None` when it opens the installed app.
pub fn wanted(root: &Path, profile: &Profile, recipe: &Recipe, source: &InstalledApp, usual_data_dir: Option<&Path>) -> Option<AppCopy> {
    let on_usual_folder = profile.adopted || usual_data_dir == Some(profile.data_dir.as_path());
    if !recipe.isolation.own_icon_copy || on_usual_folder {
        return None;
    }
    let display_name = format!("{} {}", recipe.name, profile.name);
    let (launch_args, launch_env) = crate::matching::launch_plan(profile, recipe);
    Some(AppCopy {
        app_path: folder(root, &profile.id).join(format!("{}.app", display_name.replace('/', "-"))),
        bundle_id: format!("dev.twiins.copy.{}.{}", recipe.id, profile.id),
        letter: profile.name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_default(),
        colour: profile.colour.clone(),
        display_name,
        source_version: source.version.clone(),
        layout: LAYOUT,
        launch_args,
        launch_env,
    })
}

/// The copy last made for this profile, if it is still on disk.
pub fn built(root: &Path, profile_id: &str) -> Option<AppCopy> {
    let text = std::fs::read_to_string(folder(root, profile_id).join(RECORD)).ok()?;
    let copy: AppCopy = serde_json::from_str(&text).ok()?;
    copy.app_path.is_dir().then_some(copy)
}

/// Clears the profile's folder, lets `make` build the copy, and records it last so an interrupted build is redone.
pub fn rebuild(root: &Path, profile_id: &str, copy: &AppCopy, make: impl FnOnce() -> Result<()>) -> Result<()> {
    remove(root, profile_id)?;
    make()?;
    std::fs::write(folder(root, profile_id).join(RECORD), serde_json::to_string_pretty(copy)?)
        .with_context(|| format!("recording the copy for {profile_id}"))
}

pub fn remove(root: &Path, profile_id: &str) -> Result<()> {
    let folder = folder(root, profile_id);
    if folder.exists() {
        std::fs::remove_dir_all(&folder).with_context(|| format!("deleting {}", folder.display()))?;
    }
    Ok(())
}

/// Whether any running process was started from the profile's copy.
pub fn in_use(root: &Path, profile_id: &str, processes: &[Process]) -> bool {
    let prefix = format!("{}/", folder(root, profile_id).display());
    processes.iter().any(|process| process.command.starts_with(&prefix))
}

/// Deletes copies left by removed profiles once nothing runs from them.
pub fn remove_unused(root: &Path, profile_ids: &[&str], processes: &[Process]) -> Result<()> {
    let Ok(entries) = std::fs::read_dir(root.join("apps")) else { return Ok(()) };
    for entry in entries.flatten() {
        let id = entry.file_name().to_string_lossy().into_owned();
        if !profile_ids.contains(&id.as_str()) && !in_use(root, &id, processes) {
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
