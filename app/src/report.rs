//! A problem report the user can copy. It holds no names, folders or links.
use crate::actions::twiins;
use std::process::Command;

fn macos_version() -> String {
    Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .unwrap_or_default()
}

pub fn build(problem_code: &str) -> String {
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
        format!("Accounts: {} ({open_count} open)", profiles.len()),
        format!("Link routing: {}", if twiins.links_come_to_twiins().unwrap_or(false) { "on" } else { "off" }),
        format!("Apps: {}", apps.join(", ")),
    ]
    .join("\n")
}
