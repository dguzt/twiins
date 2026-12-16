//! Things the user can do from either the menu or the window.
use crate::upkeep::Links;
use anyhow::Result;
use tauri::{AppHandle, Manager};
use twiins_core::links::LinkWatch;
use twiins_core::system::MacOs;
use twiins_core::Twiins;

pub fn twiins() -> Twiins<MacOs> {
    Twiins::new(MacOs)
}

pub fn open_account(id: &str) -> Result<()> {
    twiins().open(id)?;
    Ok(())
}

pub fn set_link_handling(app: &AppHandle, on: bool) -> Result<()> {
    twiins().set_link_routing(on)?;
    *app.state::<Links>().0.lock().unwrap() = LinkWatch::default();
    Ok(())
}

/// Every problem found with the current setup, in the user's language. Empty means all is well.
pub fn health() -> Result<Vec<String>> {
    let twiins = twiins();
    let problems = twiins.health()?;
    let texts = twiins.texts()?;
    Ok(problems.iter().map(|problem| problem.message(&texts)).collect())
}
