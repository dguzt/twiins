//! Sets up several accounts at once: first what would change, then all of it or none.
use crate::account::Account;
use crate::system::System;
use crate::{ensure_own_folders, NewAccount, TerminalCommand, Twiins};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize)]
pub struct RequestedAccount {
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
    pub account: Account,
    pub command: Option<TerminalCommand>,
}

impl RequestedAccount {
    fn account(&self) -> NewAccount<'_> {
        NewAccount { app: &self.app, name: &self.name, colour: &self.colour, existing_data_dir: None, existing_config_dir: self.settings_folder.clone() }
    }
}

impl<S: System> Twiins<S> {
    /// What `set_up` would make. Nothing is written.
    pub fn plan_setup(&self, requested: &[RequestedAccount]) -> Result<Vec<PlannedAccount>> {
        let recipes = self.recipes()?;
        let planned = self.planned_accounts(&self.load()?.accounts, requested)?;
        Ok(planned.into_iter().map(|account| PlannedAccount { command: self.terminal_command(&account, &recipes), account }).collect())
    }

    pub fn set_up(&self, requested: &[RequestedAccount]) -> Result<Vec<Account>> {
        self.change(|file| {
            let planned = self.planned_accounts(&file.accounts, requested)?;
            for account in planned.iter().filter(|account| !account.adopted) {
                self.make_folders(account)?;
            }
            file.accounts.extend(planned.iter().cloned());
            Ok(planned)
        })
    }

    fn planned_accounts(&self, existing: &[Account], requested: &[RequestedAccount]) -> Result<Vec<Account>> {
        let mut accounts = existing.to_vec();
        for request in requested {
            let account = if request.original {
                self.original(&accounts, &request.app, &request.name, &request.colour)?
            } else {
                self.separate(&accounts, request.account())?
            };
            ensure_own_folders(&account, &accounts)?;
            accounts.push(Account { no_terminal_command: !request.terminal_command, ..account });
        }
        Ok(accounts.split_off(existing.len()))
    }
}
