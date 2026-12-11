//! A problem report the user can copy. It holds no names, folders or links.
use crate::actions::twiins;
use crate::helper;
use std::process::Command;
use tauri::AppHandle;

fn macos_version() -> String {
    Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .unwrap_or_default()
}

pub fn build(app: &AppHandle, problem_code: &str) -> String {
    let twiins = twiins();
    let profiles = twiins.profiles().unwrap_or_default();
    let open_count = profiles.iter().filter(|profile| profile.pid.is_some()).count();
    let apps: Vec<String> = twiins
        .supported_apps()
        .unwrap_or_default()
        .into_iter()
        .filter(|app| app.installed)
        .map(|app| format!("{} {} ({:?})", app.recipe_id, app.version.unwrap_or_default(), app.availability))
        .collect();
    [
        format!("Twiins {}", env!("CARGO_PKG_VERSION")),
        format!("macOS {}", macos_version()),
        format!("Language: {}", twiins.language().unwrap_or("en")),
        format!("Problem: {problem_code}"),
        format!("Profiles: {} ({open_count} open)", profiles.len()),
        format!("Link routing: {}", if helper::links_handled_by_twiins(app) { "on" } else { "off" }),
        format!("Apps: {}", apps.join(", ")),
    ]
    .join("\n")
}
