//! Things the user can do from either the menu or the window.
use crate::helper;
use anyhow::Result;
use tauri::AppHandle;
use twiins_core::error::UserError;
use twiins_core::system::MacOs;
use twiins_core::Twiins;

pub fn twiins() -> Twiins<MacOs> {
    Twiins::new(MacOs)
}

pub fn open_profile(app: &AppHandle, id: &str) -> Result<()> {
    twiins().open(id)?;
    if twiins().links_claimed().unwrap_or(false) {
        let _ = helper::run(app, "--register");
    }
    Ok(())
}

pub fn set_link_handling(app: &AppHandle, on: bool) -> Result<()> {
    helper::run(app, if on { "--register" } else { "--restore" })?;
    twiins().set_links_claimed(on)
}

/// Every problem found with the current setup, in the user's language. Empty means all is well.
pub fn health(app: &AppHandle) -> Result<Vec<String>> {
    let twiins = twiins();
    let mut problems = twiins.health()?;
    if twiins.links_claimed()? && !helper::links_handled_by_twiins(app) {
        problems.push(UserError::new("health_links_taken"));
    }
    let texts = twiins.texts()?;
    Ok(problems.iter().map(|problem| problem.message(&texts)).collect())
}
