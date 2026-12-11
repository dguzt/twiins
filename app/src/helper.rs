//! Talks to the bundled link helper, which owns everything about link handling.
use anyhow::Result;
use std::path::PathBuf;
use std::process::Command;
use tauri::{AppHandle, Manager};
use twiins_core::error::UserError;

const HELPER_FOLDER: &str = "Twiins Link Helper.app/Contents/MacOS";
const LINK_HELPER: &str = "twiins-link-helper";

pub fn binary(app: &AppHandle, name: &str) -> Option<PathBuf> {
    let bundled = app.path().resource_dir().ok().map(|dir| dir.join(HELPER_FOLDER).join(name));
    let development = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../helper/build").join(HELPER_FOLDER).join(name);
    bundled.into_iter().chain([development]).find(|path| path.is_file())
}

pub fn run(app: &AppHandle, argument: &str) -> Result<String> {
    let helper = binary(app, LINK_HELPER).ok_or_else(|| UserError::new("error_helper_missing"))?;
    let output = Command::new(helper).arg(argument).output()?;
    if !output.status.success() {
        return Err(UserError::new("error_links_refused").into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

pub fn links_handled_by_twiins(app: &AppHandle) -> bool {
    run(app, "--status").map(|status| status.contains("handled by Twiins")).unwrap_or(false)
}
