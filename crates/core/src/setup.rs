//! Sets up several accounts at once: first what would change, then all of it or none.
use crate::error::UserError;
use crate::profile::Profile;
use crate::system::System;
use crate::{NewProfile, TerminalCommand, Twiins};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize)]
pub struct NewAccount {
    pub app: String,
    pub name: String,
    pub colour: String,
    /// Keeps the app's usual window and folders instead of getting its own.
    pub original: bool,
    pub settings_folder: Option<PathBuf>,
    pub terminal_command: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlannedAccount {
    #[serde(flatten)]
    pub profile: Profile,
    pub command: Option<TerminalCommand>,
}

impl NewAccount {
    fn profile(&self) -> NewProfile<'_> {
        NewProfile { app: &self.app, name: &self.name, colour: &self.colour, existing_data_dir: None, existing_config_dir: self.settings_folder.clone() }
    }
}

impl<S: System> Twiins<S> {
    /// What `set_up` would make. Nothing is written.
    pub fn plan_setup(&self, accounts: &[NewAccount]) -> Result<Vec<PlannedAccount>> {
        let recipes = self.recipes()?;
        let planned = self.planned_profiles(&self.load()?.profiles, accounts)?;
        Ok(planned.into_iter().map(|profile| PlannedAccount { command: self.terminal_command(&profile, &recipes), profile }).collect())
    }

    pub fn set_up(&self, accounts: &[NewAccount]) -> Result<Vec<Profile>> {
        self.change(|file| {
            let planned = self.planned_profiles(&file.profiles, accounts)?;
            for profile in planned.iter().filter(|profile| !profile.adopted) {
                self.make_folders(profile)?;
            }
            file.profiles.extend(planned.iter().cloned());
            Ok(planned)
        })
    }

    fn planned_profiles(&self, existing: &[Profile], accounts: &[NewAccount]) -> Result<Vec<Profile>> {
        let mut profiles = existing.to_vec();
        for account in accounts {
            let profile = if account.original {
                self.original(&profiles, &account.app, &account.name, &account.colour)?
            } else {
                self.separate(&profiles, account.profile())?
            };
            let shared = profiles.iter().find(|other| profile.config_dir.is_some() && other.config_dir == profile.config_dir);
            if let Some(folder) = shared.and_then(|other| other.config_dir.as_ref()) {
                return Err(UserError::new("error_folder_in_use").with("folder", folder.display()).into());
            }
            profiles.push(Profile { no_terminal_command: !account.terminal_command, ..profile });
        }
        Ok(profiles.split_off(existing.len()))
    }
}
