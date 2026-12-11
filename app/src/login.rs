//! Whether Twiins opens when the user logs in, kept as a launch agent in the user's Library.
use anyhow::{Context, Result};
use std::path::PathBuf;
use twiins_core::error::UserError;

const LABEL: &str = "dev.twiins.desktop";
pub const QUIET_START: &str = "--quiet-start";

fn agent_file() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/LaunchAgents").join(format!("{LABEL}.plist")))
}

fn app_bundle() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    executable.ancestors().find(|path| path.extension().is_some_and(|e| e == "app")).map(PathBuf::from)
}

pub fn is_on() -> bool {
    agent_file().is_some_and(|file| file.is_file())
}

fn write_agent() -> Result<()> {
    let file = agent_file().context("no home folder")?;
    let bundle = app_bundle().context("not running from an app bundle")?;
    let mut agent = plist::Dictionary::new();
    agent.insert("Label".into(), LABEL.into());
    agent.insert("RunAtLoad".into(), true.into());
    let arguments = ["/usr/bin/open", "-a", &bundle.to_string_lossy(), "--args", QUIET_START];
    agent.insert("ProgramArguments".into(), plist::Value::Array(arguments.iter().map(|a| (*a).into()).collect()));
    std::fs::create_dir_all(file.parent().context("no parent folder")?)?;
    plist::Value::Dictionary(agent).to_file_xml(&file)?;
    Ok(())
}

fn remove_agent() -> Result<()> {
    match agent_file() {
        Some(file) if file.is_file() => Ok(std::fs::remove_file(file)?),
        _ => Ok(()),
    }
}

pub fn set(on: bool) -> Result<()> {
    let changed = if on { write_agent() } else { remove_agent() };
    changed.map_err(|_| UserError::new("error_login_item").into())
}
