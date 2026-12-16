pub mod account_folder;
pub mod app_copy;
pub mod app_state;
pub mod conversation;
pub mod discovery;
pub mod error;
pub mod i18n;
pub mod links;
pub mod matching;
pub mod profile;
pub mod recipe;
pub mod setup;
mod signing;
pub mod system;
pub mod transfer;

use anyhow::{Context, Result};
use error::UserError;
use app_copy::AppCopy;
use app_state::AppState;
use links::LinkWatch;
use profile::{LinkRouting, Loaded, Profile, ProfileFile};
use recipe::{Recipe, Strategy};
use serde::Serialize;
use std::path::{Path, PathBuf};
pub use matching::launch_plan;
use matching::{astray_pid, running_pid, started_without_own_folder};
use system::{InstalledApp, System};

const COPIES_LOCK: &str = "copies.lock";
const PROFILES_LOCK: &str = "profiles.lock";

pub struct Twiins<S: System> {
    system: S,
    root: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
pub struct SupportedApp {
    pub recipe_id: String,
    pub name: String,
    pub status: recipe::Status,
    pub availability: Availability,
    pub note: Option<String>,
    pub installed: bool,
    pub separate_settings: bool,
    pub version: Option<String>,
    pub path: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Availability {
    Ready,
    Reported,
    Untested,
    Broken,
    CannotSeparate,
}

pub fn availability(recipe: &Recipe) -> Availability {
    if recipe.isolation.strategy == Strategy::Unsupported {
        return Availability::CannotSeparate;
    }
    match recipe.evidence.status {
        recipe::Status::Verified => Availability::Ready,
        recipe::Status::Reported => Availability::Reported,
        recipe::Status::Untested => Availability::Untested,
        recipe::Status::Broken => Availability::Broken,
    }
}

fn ensure_ready(recipe: &Recipe) -> Result<()> {
    match availability(recipe) {
        Availability::Ready => Ok(()),
        Availability::CannotSeparate => Err(UserError::new("error_cannot_separate").with("app", &recipe.name).into()),
        Availability::Broken => Err(UserError::new("error_does_not_work").with("app", &recipe.name).into()),
        Availability::Reported | Availability::Untested => {
            Err(UserError::new("error_not_tested").with("app", &recipe.name).into())
        }
    }
}

/// Sessions a window started on another settings folder would leave behind if reopened on its own.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Carry {
    pub from: String,
    pub to: String,
    pub sessions: usize,
    /// Sessions in both folders with different content. They stay as they are.
    pub in_both: usize,
}

struct CarryPlan {
    from: PathBuf,
    to: PathBuf,
    missing: Vec<PathBuf>,
    in_both: usize,
}

/// A removed profile whose folders are still on disk.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LeftBehind {
    pub id: String,
    pub name: String,
    pub colour: String,
    /// Only what would go to the Trash.
    pub bytes: u64,
    pub sessions: usize,
    /// A settings folder Twiins did not make or another profile uses. It stays.
    pub kept_folder: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TerminalCommand {
    pub name: String,
    /// Another program already goes by this name, so Twiins leaves it alone.
    pub taken: bool,
    /// The app's own command, for the profile on its usual settings folder. Twiins neither makes nor removes it.
    pub usual: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Warning {
    pub code: &'static str,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Usage {
    pub data_bytes: u64,
    pub settings_bytes: Option<u64>,
    pub sessions: usize,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum LinksState {
    Active,
    /// Not here yet; Twiins is still claiming them.
    Recovering,
    /// Another app keeps them and Twiins stopped trying.
    Taken,
    Off,
    OneAccount,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProfileStatus {
    #[serde(flatten)]
    pub profile: Profile,
    pub app_name: String,
    pub pid: Option<i32>,
    pub warnings: Vec<Warning>,
    pub needs_reopen: bool,
    pub command: Option<TerminalCommand>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Candidate {
    pub profile_id: String,
    pub name: String,
    pub colour: String,
    pub label: String,
    pub pid: i32,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct ChooserTexts {
    pub title: String,
    pub detail: String,
    pub cancel: String,
}

pub fn colour_dot(colour: &str) -> &'static str {
    match colour {
        "blue" => "🔵",
        "orange" => "🟠",
        "green" => "🟢",
        "purple" => "🟣",
        "red" => "🔴",
        "yellow" => "🟡",
        _ => "⚪️",
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Route {
    pub candidates: Vec<Candidate>,
    pub fallback_profile_id: Option<String>,
    pub texts: ChooserTexts,
}

pub struct NewProfile<'a> {
    pub app: &'a str,
    pub name: &'a str,
    pub colour: &'a str,
    pub existing_data_dir: Option<PathBuf>,
    pub existing_config_dir: Option<PathBuf>,
}

impl<S: System> Twiins<S> {
    pub fn new(system: S) -> Self {
        let root = match std::env::var_os("TWIINS_HOME") {
            Some(custom) => PathBuf::from(custom),
            None => system.home().join("Library/Application Support/Twiins"),
        };
        Twiins { system, root }
    }

    pub fn with_root(system: S, root: PathBuf) -> Self {
        Twiins { system, root }
    }

    pub fn profiles_path(&self) -> PathBuf {
        self.root.join("profiles.json")
    }

    fn load(&self) -> Result<ProfileFile> {
        match profile::load(&self.profiles_path())? {
            Loaded::Ok(file) => Ok(file),
            Loaded::Missing => Ok(ProfileFile::default()),
            Loaded::Damaged { backup } => Err(UserError::new("error_profiles_damaged")
                .with("backup", backup.display())
                .with("file", self.profiles_path().display())
                .into()),
        }
    }

    /// Gives every profile with its own settings folder a terminal command, and removes the commands of profiles that are gone.
    pub fn sync_terminal_commands(&self) -> Result<()> {
        self.sync_commands(&self.load()?)
    }

    fn sync_commands(&self, file: &ProfileFile) -> Result<()> {
        let recipes = self.recipes()?;
        let wanted = file.profiles.iter().filter(|profile| !profile.no_terminal_command);
        let commands: Vec<account_folder::Command> = wanted.filter_map(|profile| self.command_of(profile, &recipes)).collect();
        account_folder::sync(&self.commands_folder(), &commands)
    }

    fn commands_folder(&self) -> PathBuf {
        self.system.home().join(".local/bin")
    }

    fn command_of(&self, profile: &Profile, recipes: &[Recipe]) -> Option<account_folder::Command> {
        let recipe = recipes.iter().find(|recipe| recipe.id == profile.app)?;
        let base = recipe.account_folder.command.as_deref()?;
        let config_dir = profile.config_dir.as_ref().filter(|dir| self.default_config_dir(recipe).as_ref() != Some(dir))?;
        let env: Vec<(String, PathBuf)> =
            recipe.isolation.env.iter().filter(|(_, value)| value.as_str() == "{config_dir}").map(|(key, _)| (key.clone(), config_dir.clone())).collect();
        Some(account_folder::command(base, &profile.id, &profile.name, &env, &self.system.home()))
    }

    fn terminal_command(&self, profile: &Profile, recipes: &[Recipe]) -> Option<TerminalCommand> {
        let Some(account_folder::Command { name, .. }) = self.command_of(profile, recipes) else {
            let recipe = recipes.iter().find(|recipe| recipe.id == profile.app)?;
            profile.config_dir.as_ref()?;
            return Some(TerminalCommand { name: recipe.account_folder.command.clone()?, taken: false, usual: true });
        };
        Some(TerminalCommand { taken: account_folder::is_taken(&self.commands_folder(), &name), usual: false, name })
    }

    pub fn set_terminal_command(&self, id: &str, on: bool) -> Result<()> {
        self.change(|file| {
            let index = position(&file.profiles, id)?;
            file.profiles[index].no_terminal_command = !on;
            Ok(())
        })
    }

    fn new_folder(&self, usual: Option<PathBuf>, id: &str, fallback: &str) -> PathBuf {
        match usual {
            Some(usual) => account_folder::beside(&usual, id),
            None => self.root.join("profiles").join(id).join(fallback),
        }
    }

    fn write_instructions(&self, recipe: &Recipe, profile_name: &str, config_dir: &Path) -> Result<()> {
        let notes = &recipe.account_folder;
        let (Some(file), Some(template)) = (&notes.instructions_file, &notes.instructions) else {
            return Ok(());
        };
        let path = config_dir.join(file);
        if path.exists() {
            return Ok(());
        }
        let home = self.system.home();
        let usual = recipe.isolation.default_config_dir.clone().unwrap_or_default();
        let text = account_folder::instructions(template, profile_name, &account_folder::shown(config_dir, &home), &usual);
        std::fs::write(&path, text).with_context(|| format!("writing {}", path.display()))
    }

    /// Folders Twiins made for the profile. Profiles from older versions kept them under Twiins' own folder.
    fn owned_folders(&self, profile: &Profile) -> Vec<PathBuf> {
        if !profile.created_folders.is_empty() {
            return profile.created_folders.clone();
        }
        let older = self.root.join("profiles").join(&profile.id);
        if !profile.adopted && profile.data_dir.starts_with(&older) { vec![older] } else { vec![] }
    }

    /// Reads the profiles, applies `edit` and saves them with no other change slipping in between. Nothing is saved if `edit` fails.
    fn change<T>(&self, edit: impl FnOnce(&mut ProfileFile) -> Result<T>) -> Result<T> {
        let _one_at_a_time = self.lock(PROFILES_LOCK)?;
        let mut file = self.load()?;
        let result = edit(&mut file)?;
        profile::save(&self.profiles_path(), &file)?;
        self.sync_commands(&file)?;
        Ok(result)
    }

    pub fn recipes(&self) -> Result<Vec<Recipe>> {
        recipe::bundled()
    }

    fn recipe(&self, id: &str) -> Result<Recipe> {
        self.recipes()?
            .into_iter()
            .find(|r| r.id == id)
            .ok_or_else(|| UserError::new("error_unknown_app").with("app", id).into())
    }

    fn installed(&self, recipe: &Recipe) -> Option<InstalledApp> {
        self.system.installed_apps().into_iter().find(|app| app.bundle_id == recipe.bundle_id)
    }

    pub fn supported_apps(&self) -> Result<Vec<SupportedApp>> {
        let installed = self.system.installed_apps();
        let mut apps: Vec<SupportedApp> = self
            .recipes()?
            .into_iter()
            .map(|recipe| {
                let app = installed.iter().find(|app| app.bundle_id == recipe.bundle_id);
                SupportedApp {
                    availability: availability(&recipe),
                    note: recipe.isolation.reason.clone().or_else(|| recipe.evidence.notes.clone()),
                    separate_settings: recipe.supports_config_dir(),
                    recipe_id: recipe.id,
                    name: recipe.name,
                    status: recipe.evidence.status,
                    installed: app.is_some(),
                    version: app.and_then(|a| a.version.clone()),
                    path: app.map(|a| a.path.clone()),
                }
            })
            .collect();
        apps.sort_by(|a, b| (a.availability, !a.installed, &a.name).cmp(&(b.availability, !b.installed, &b.name)));
        Ok(apps)
    }

    pub fn links_come_to_twiins(&self) -> Result<bool> {
        self.system.links_come_to_twiins()
    }

    /// The person's own choice, which from then on replaces the automatic one.
    pub fn set_link_routing(&self, on: bool) -> Result<()> {
        self.system.route_links(on)?;
        self.change(|file| {
            file.link_routing = if on { LinkRouting::On } else { LinkRouting::Off };
            Ok(())
        })
    }

    pub fn links_state(&self, watch: &LinkWatch) -> Result<LinksState> {
        if !self.wants_links()? {
            return Ok(if self.load()?.link_routing == LinkRouting::Off { LinksState::Off } else { LinksState::OneAccount });
        }
        Ok(match (self.system.links_come_to_twiins()?, watch.gave_up()) {
            (true, _) => LinksState::Active,
            (false, false) => LinksState::Recovering,
            (false, true) => LinksState::Taken,
        })
    }

    pub fn recover_links(&self, watch: &mut LinkWatch) -> Result<()> {
        *watch = LinkWatch::default();
        self.system.route_links(true)
    }

    /// Puts sign-in links where they should go when they have drifted. Meant to be called every few seconds.
    pub fn keep_links(&self, watch: &mut LinkWatch) -> Result<()> {
        let wanted = self.wants_links()?;
        if self.system.links_come_to_twiins()? == wanted {
            watch.all_is_well();
        } else if watch.may_claim() {
            self.system.route_links(wanted)?;
        }
        Ok(())
    }

    fn wants_links(&self) -> Result<bool> {
        let file = self.load()?;
        let recipes = self.recipes()?;
        let takes_links = |profile: &&Profile| recipes.iter().any(|recipe| recipe.id == profile.app && !recipe.links.schemes.is_empty());
        Ok(match file.link_routing {
            LinkRouting::On => true,
            LinkRouting::Off => false,
            LinkRouting::Automatic => file.profiles.iter().filter(takes_links).count() > 1,
        })
    }

    pub fn language_setting(&self) -> Result<Option<String>> {
        Ok(self.load()?.language)
    }

    pub fn set_language(&self, language: Option<String>) -> Result<()> {
        self.change(|file| {
            file.language = language.filter(|code| i18n::LANGUAGES.contains(&code.as_str()));
            Ok(())
        })
    }

    pub fn language(&self) -> Result<&'static str> {
        Ok(i18n::resolve(self.load()?.language.as_deref(), &self.system.preferred_language()))
    }

    pub fn texts(&self) -> Result<i18n::Texts> {
        Ok(i18n::texts(self.language()?))
    }

    pub fn profiles(&self) -> Result<Vec<ProfileStatus>> {
        let file = self.load()?;
        let recipes = self.recipes()?;
        let processes = self.system.processes();
        let installed = self.system.installed_apps();
        let texts = self.texts()?;
        let states: Vec<AppState> = file.profiles.iter().map(|profile| app_state::read(&profile.data_dir)).collect();
        Ok(file
            .profiles
            .iter()
            .enumerate()
            .map(|(index, profile)| {
                let recipe = recipes.iter().find(|r| r.id == profile.app);
                let app = recipe.and_then(|r| installed.iter().find(|a| a.bundle_id == r.bundle_id));
                let app_name = recipe.map(|r| r.name.clone()).unwrap_or_else(|| profile.app.clone());
                let pid = match (recipe, app) {
                    (Some(recipe), Some(app)) => running_pid(
                        profile,
                        recipe,
                        &self.executables(profile, app),
                        &processes,
                        self.default_data_dir(recipe).as_deref(),
                    ),
                    _ => None,
                };
                let mut warnings: Vec<UserError> = Vec::new();
                let mut needs_reopen = false;
                let version = app.and_then(|a| a.version.as_deref());
                let astray = self.astray_pid_of(profile, &processes);
                if astray.is_some() {
                    warnings.push(UserError::new("warning_wrong_folder"));
                    needs_reopen = true;
                }
                let mixed = recipe.is_some_and(|recipe| self.mixes_folders(recipe, &profile.data_dir, profile.config_dir.as_deref()));
                if mixed {
                    warnings.push(UserError::new("warning_mixed_folders").with("app", &app_name));
                }
                if recipe.is_some_and(|recipe| self.shadows_original(recipe, profile)) {
                    warnings.push(UserError::new("warning_beside_original").with("app", &app_name));
                }
                if let (Some(recipe), Some(pid)) = (recipe, pid) {
                    if self.runs_with_another_accounts_settings(profile, recipe, pid, &processes) {
                        if !mixed {
                            warnings.push(UserError::new("warning_opened_outside").with("app", &app_name));
                        }
                        needs_reopen = true;
                    }
                    if let Some(old) = version.and_then(|installed| states[index].outdated_version(pid, installed)) {
                        warnings.push(UserError::new("warning_outdated").with("app", &app_name).with("version", old));
                        needs_reopen = true;
                    }
                }
                if warnings.is_empty() && !profile.adopted && !profile.data_dir.is_dir() {
                    warnings.push(UserError::new("warning_folder_missing"));
                }
                if version.is_some_and(|installed| states[index].update_waiting(installed).is_some()) {
                    warnings.push(UserError::new("warning_update_waiting").with("app", &app_name));
                }
                let twin = file.profiles[..index].iter().zip(&states).find(|(other, state)| {
                    other.app == profile.app && state.account.is_some() && state.account == states[index].account
                });
                if let Some((other, _)) = twin {
                    warnings.push(UserError::new("warning_same_account").with("other", &other.name));
                }
                ProfileStatus {
                    profile: profile.clone(),
                    app_name,
                    pid: astray.or(pid),
                    warnings: warnings.iter().map(|warning| Warning { code: warning.code, message: warning.message(&texts) }).collect(),
                    needs_reopen,
                    command: self.terminal_command(profile, &recipes),
                }
            })
            .collect())
    }

    fn runs_with_another_accounts_settings(&self, profile: &Profile, recipe: &Recipe, pid: i32, processes: &[system::Process]) -> bool {
        !profile.adopted
            && profile.config_dir.is_some()
            && profile.config_dir != self.default_config_dir(recipe)
            && started_without_own_folder(recipe, pid, processes)
    }

    fn pid_of(&self, profile: &Profile) -> Option<i32> {
        let recipe = self.recipe(&profile.app).ok()?;
        let app = self.installed(&recipe)?;
        running_pid(profile, &recipe, &self.executables(profile, &app), &self.system.processes(), self.default_data_dir(&recipe).as_deref())
    }

    fn astray_pid_of(&self, profile: &Profile, processes: &[system::Process]) -> Option<i32> {
        let recipe = self.recipe(&profile.app).ok()?;
        let app = self.installed(&recipe)?;
        let copy = app_copy::built(&self.root, &profile.id)?;
        astray_pid(profile, &recipe, &app_copy::as_app(&copy, &app).executable, processes)
    }

    /// The installed app's executable, and that of the profile's copy when one was made.
    fn executables(&self, profile: &Profile, app: &InstalledApp) -> Vec<PathBuf> {
        let copy = app_copy::built(&self.root, &profile.id).map(|copy| app_copy::as_app(&copy, app).executable);
        std::iter::once(app.executable.clone()).chain(copy).collect()
    }

    /// The app to launch for the profile: the installed one, or its own copy, made or remade when out of date.
    fn app_to_launch(&self, profile: &Profile, recipe: &Recipe, app: InstalledApp) -> Result<InstalledApp> {
        let Some(wanted) = self.wanted_copy(profile, recipe, &app) else {
            return Ok(app);
        };
        let current = app_copy::built(&self.root, &profile.id);
        let in_use = current.is_some() && app_copy::in_use(&self.root, &profile.id, &self.system.processes());
        if current.as_ref() != Some(&wanted) && !in_use {
            self.remake_copy(profile, recipe, &wanted, &app)?;
        }
        let copy = app_copy::built(&self.root, &profile.id).ok_or_else(|| UserError::new("error_copy_failed").with("app", &app.name))?;
        let copy = app_copy::as_app(&copy, &app);
        if app_copy::take_keychain_question(&self.root, &profile.id) {
            self.ask_for_the_saved_sign_in(recipe, &copy)?;
        }
        Ok(copy)
    }

    fn wanted_copy(&self, profile: &Profile, recipe: &Recipe, app: &InstalledApp) -> Option<AppCopy> {
        app_copy::wanted(&self.root, profile, recipe, app, self.default_data_dir(recipe).as_deref())
    }

    /// Builds the copy aside and swaps it in, unless the app updated or the copy was opened while it was being built.
    fn remake_copy(&self, profile: &Profile, recipe: &Recipe, wanted: &AppCopy, app: &InstalledApp) -> Result<()> {
        let staged = app_copy::staged(&self.root, &profile.id, wanted)?;
        self.system.make_copy(app, &staged, &self.root.join("signing"))?;
        let same_app = self.installed(recipe).as_ref() == Some(app);
        if !same_app || app_copy::in_use(&self.root, &profile.id, &self.system.processes()) {
            return app_copy::discard_staged(&self.root, &profile.id);
        }
        app_copy::install(&self.root, &profile.id, &staged, wanted)?;
        self.system.register_app(&wanted.app_path);
        Ok(())
    }

    fn ask_for_the_saved_sign_in(&self, recipe: &Recipe, copy: &InstalledApp) -> Result<()> {
        let Some(service) = &recipe.isolation.keychain_service else { return Ok(()) };
        let texts = self.texts()?;
        let prompt = system::KeychainPrompt {
            explanation: i18n::fill(&texts["keychain_share_explanation"], "app", &copy.name),
            proceed: texts["keychain_share_continue"].clone(),
            cancel: texts["cancel"].clone(),
        };
        let _ = self.system.share_keychain_items(service, copy, &prompt);
        Ok(())
    }

    /// Brings every copy already made up to date with its account and the installed app, without asking for anything.
    /// Copies in use wait for the next call. One that fails does not stop the rest.
    pub fn repair_copies(&self) -> Result<()> {
        let mut outcome = Ok(());
        for profile in self.load()?.profiles {
            outcome = outcome.and(self.repair_copy(&profile.id));
        }
        let _one_at_a_time = self.lock(COPIES_LOCK)?;
        self.remove_unused_copies(&self.load()?)?;
        outcome
    }

    fn repair_copy(&self, id: &str) -> Result<()> {
        let _one_at_a_time = self.lock(COPIES_LOCK)?;
        let file = self.load()?;
        let Some(profile) = file.profiles.iter().find(|profile| profile.id == id) else { return Ok(()) };
        let recipe = self.recipe(&profile.app)?;
        let Some(app) = self.installed(&recipe) else { return Ok(()) };
        if !app_copy::was_made(&self.root, id) || app_copy::in_use(&self.root, id, &self.system.processes()) {
            return Ok(());
        }
        match self.wanted_copy(profile, &recipe, &app) {
            None => app_copy::remove(&self.root, id),
            Some(wanted) if app_copy::built(&self.root, id).as_ref() == Some(&wanted) => Ok(()),
            Some(wanted) => self.remake_copy(profile, &recipe, &wanted, &app),
        }
    }

    fn remove_unused_copies(&self, file: &ProfileFile) -> Result<()> {
        let ids: Vec<&str> = file.profiles.iter().map(|p| p.id.as_str()).collect();
        app_copy::remove_unused(&self.root, &ids, &self.system.processes())
    }

    /// Holds `name` until dropped, against other threads and other Twiins processes alike. Taking it twice in one call deadlocks.
    fn lock(&self, name: &str) -> Result<std::fs::File> {
        std::fs::create_dir_all(&self.root).with_context(|| format!("creating {}", self.root.display()))?;
        let path = self.root.join(name);
        let file = std::fs::File::create(&path).with_context(|| format!("opening {}", path.display()))?;
        file.lock().with_context(|| format!("locking {}", path.display()))?;
        Ok(file)
    }

    pub fn has_ended(&self, pid: i32) -> bool {
        !self.system.processes().iter().any(|process| process.pid == pid)
    }

    /// Asks the profile's window to close, the one on the wrong folder first, and returns its process id.
    pub fn quit(&self, id: &str) -> Result<Option<i32>> {
        let file = self.load()?;
        let profile = &file.profiles[position(&file.profiles, id)?];
        let pid = self.astray_pid_of(profile, &self.system.processes()).or_else(|| self.pid_of(profile));
        if let Some(pid) = pid {
            self.system.quit(pid);
        }
        Ok(pid)
    }

    fn closed_profile(&self, id: &str) -> Result<Profile> {
        let file = self.load()?;
        let profile = file.profiles[position(&file.profiles, id)?].clone();
        if self.pid_of(&profile).is_some() {
            return Err(UserError::new("error_close_first").with("name", &profile.name).into());
        }
        Ok(profile)
    }

    /// Copies the profile's folders into a new folder inside `destination` and returns that folder.
    pub fn back_up(&self, id: &str, destination: &Path) -> Result<PathBuf> {
        let profile = self.closed_profile(id)?;
        let base = format!("{} backup", profile.name.replace('/', "-"));
        let folder = (1..)
            .map(|copy| destination.join(if copy == 1 { base.clone() } else { format!("{base} {copy}") }))
            .find(|candidate| !candidate.exists())
            .expect("an unused folder name");
        std::fs::create_dir_all(&folder).with_context(|| format!("creating {}", folder.display()))?;
        self.system.copy_folder(&profile.data_dir, &folder.join("data"))?;
        if let Some(config_dir) = profile.config_dir.as_deref().filter(|dir| dir.is_dir()) {
            self.system.copy_folder(config_dir, &folder.join("config"))?;
        }
        Ok(folder)
    }

    /// Moves the profile's folders to the Trash and gives it empty ones. Only for folders Twiins created.
    pub fn start_over(&self, id: &str) -> Result<()> {
        let profile = self.closed_profile(id)?;
        ensure_own_folders(&profile, &self.load()?.profiles)?;
        let owned = self.owned_folders(&profile);
        let folders = std::iter::once(&profile.data_dir).chain(profile.config_dir.as_ref());
        if owned.is_empty() || !folders.clone().all(|folder| owned.iter().any(|mine| folder.starts_with(mine))) {
            return Err(UserError::new("error_not_twiins_folders").with("name", &profile.name).into());
        }
        for folder in owned.iter().filter(|folder| folder.exists()) {
            self.system.trash(folder)?;
        }
        for folder in folders {
            std::fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
        }
        if let Some(config_dir) = &profile.config_dir {
            self.write_instructions(&self.recipe(&profile.app)?, &profile.name, config_dir)?;
        }
        Ok(())
    }

    pub fn adopt(&self, app: &str, name: &str, colour: &str) -> Result<Profile> {
        self.change(|file| {
            let profile = self.original(&file.profiles, app, name, colour)?;
            file.profiles.push(profile.clone());
            Ok(profile)
        })
    }

    pub fn add_profile(&self, new: NewProfile) -> Result<Profile> {
        self.change(|file| {
            let profile = self.separate(&file.profiles, new)?;
            ensure_own_folders(&profile, &file.profiles)?;
            self.make_folders(&profile)?;
            file.profiles.push(profile.clone());
            Ok(profile)
        })
    }

    /// The profile that keeps the app as it is. Nothing is written.
    fn original(&self, others: &[Profile], app: &str, name: &str, colour: &str) -> Result<Profile> {
        let recipe = self.recipe(app)?;
        ensure_ready(&recipe)?;
        let data_dir = self
            .default_data_dir(&recipe)
            .ok_or_else(|| UserError::new("error_no_default_folder").with("app", &recipe.name))?;
        if others.iter().any(|p| p.app == app && p.adopted) {
            return Err(UserError::new("error_already_kept").with("app", &recipe.name).into());
        }
        let config_dir = self.default_config_dir(&recipe);
        self.check_folders(&recipe, &data_dir, config_dir.as_deref(), others)?;
        Ok(Profile {
            id: profile::unique_id(name, others, |_| false),
            name: name.to_string(),
            colour: colour.to_string(),
            app: app.to_string(),
            data_dir,
            config_dir,
            adopted: true,
            last_opened_at: 0,
            created_folders: vec![],
            no_terminal_command: false,
        })
    }

    /// A profile on folders of its own, with the ones still to be made in `created_folders`. Nothing is written.
    fn separate(&self, others: &[Profile], new: NewProfile) -> Result<Profile> {
        let recipe = self.recipe(new.app)?;
        ensure_ready(&recipe)?;
        let on_usual_folder = new.existing_data_dir.is_some() && new.existing_data_dir == self.default_data_dir(&recipe);
        let usual_config_dir = self.default_config_dir(&recipe).filter(|_| on_usual_folder);
        let existing_config_dir = new.existing_config_dir.or(usual_config_dir);
        let makes_config = existing_config_dir.is_none() && recipe.supports_config_dir();
        let planned = |id: &str| {
            let data = new.existing_data_dir.is_none().then(|| self.new_folder(self.default_data_dir(&recipe), id, "data"));
            let config = makes_config.then(|| self.new_folder(self.default_config_dir(&recipe), id, "config"));
            (data, config)
        };
        let id = profile::unique_id(new.name, others, |id| {
            let (data, config) = planned(id);
            data.into_iter().chain(config).any(|folder| folder.exists())
        });
        let (made_data, made_config) = planned(&id);
        let data_dir = new.existing_data_dir.or_else(|| made_data.clone()).expect("a data folder is either given or made");
        let config_dir = existing_config_dir.or_else(|| made_config.clone());
        self.check_folders(&recipe, &data_dir, config_dir.as_deref(), others)?;
        Ok(Profile {
            id,
            name: new.name.to_string(),
            colour: new.colour.to_string(),
            app: new.app.to_string(),
            data_dir,
            config_dir,
            adopted: false,
            last_opened_at: 0,
            created_folders: made_data.into_iter().chain(made_config).collect(),
            no_terminal_command: false,
        })
    }

    fn make_folders(&self, profile: &Profile) -> Result<()> {
        for folder in std::iter::once(&profile.data_dir).chain(&profile.config_dir) {
            std::fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
        }
        match &profile.config_dir {
            Some(made) if profile.created_folders.contains(made) => self.write_instructions(&self.recipe(&profile.app)?, &profile.name, made),
            _ => Ok(()),
        }
    }

    /// Takes the profile off the list and never touches its folders. Folders Twiins made show up in `space` until freed.
    pub fn remove_profile(&self, id: &str) -> Result<Profile> {
        let _one_at_a_time = self.lock(COPIES_LOCK)?;
        let profile = self.change(|file| {
            let index = position(&file.profiles, id)?;
            let profile = file.profiles.remove(index);
            if !self.owned_folders(&profile).is_empty() {
                file.removed.retain(|old| old.id != profile.id);
                file.removed.push(profile.clone());
            }
            Ok(profile)
        })?;
        if !app_copy::in_use(&self.root, &profile.id, &self.system.processes()) {
            app_copy::remove(&self.root, &profile.id)?;
        }
        Ok(profile)
    }

    pub fn sessions_to_carry(&self, id: &str) -> Result<Option<Carry>> {
        let home = self.system.home();
        Ok(self.carry_plan(id)?.map(|plan| Carry {
            from: account_folder::shown(&plan.from, &home),
            to: account_folder::shown(&plan.to, &home),
            sessions: plan.missing.len(),
            in_both: plan.in_both,
        }))
    }

    /// Copies the sessions the window lists from the folder it runs on into the profile's own, never overwriting.
    pub fn carry_sessions(&self, id: &str) -> Result<usize> {
        let Some(plan) = self.carry_plan(id)? else { return Ok(0) };
        for transcript in &plan.missing {
            let relative = transcript.strip_prefix(&plan.from).expect("found under the folder it runs on");
            account_folder::copy_missing(transcript, &plan.to.join(relative))?;
            let companion = transcript.with_extension("");
            if companion.is_dir() {
                account_folder::copy_missing(&companion, &plan.to.join(relative).with_extension(""))?;
            }
        }
        Ok(plan.missing.len())
    }

    fn carry_plan(&self, id: &str) -> Result<Option<CarryPlan>> {
        let file = self.load()?;
        let profile = &file.profiles[position(&file.profiles, id)?];
        let recipe = self.recipe(&profile.app)?;
        let Some(pid) = self.pid_of(profile) else { return Ok(None) };
        if !self.runs_with_another_accounts_settings(profile, &recipe, pid, &self.system.processes()) {
            return Ok(None);
        }
        let (Some(from), Some(to)) = (self.default_config_dir(&recipe), profile.config_dir.clone()) else { return Ok(None) };
        let notes = &recipe.account_folder;
        let mut plan = CarryPlan { from, to, missing: vec![], in_both: 0 };
        let (Some(sessions), Some(records), Some(key)) = (&notes.sessions_folder, &notes.session_records, &notes.session_record_key) else {
            return Ok(Some(plan));
        };
        let listed = listed_sessions(&profile.data_dir.join(records), app_state::read(&profile.data_dir).account.as_deref(), key);
        let projects = std::fs::read_dir(plan.from.join(sessions)).map(|entries| entries.flatten().map(|entry| entry.path()).collect::<Vec<_>>()).unwrap_or_default();
        for project in projects.iter().filter(|project| project.is_dir()) {
            for session in &listed {
                let transcript = project.join(format!("{session}.jsonl"));
                if !transcript.is_file() {
                    continue;
                }
                let copy = plan.to.join(transcript.strip_prefix(&plan.from).expect("listed under it"));
                match std::fs::read(&copy) {
                    Err(_) => plan.missing.push(transcript),
                    Ok(existing) if existing != std::fs::read(&transcript)? => plan.in_both += 1,
                    Ok(_) => {}
                }
            }
        }
        Ok(Some(plan))
    }

    pub fn usage(&self, id: &str) -> Result<Usage> {
        let file = self.load()?;
        let profile = &file.profiles[position(&file.profiles, id)?];
        Ok(Usage {
            data_bytes: size_of(&profile.data_dir),
            settings_bytes: profile.config_dir.as_deref().map(size_of),
            sessions: sessions_of(profile, &self.recipes()?),
        })
    }

    pub fn space(&self) -> Result<Vec<LeftBehind>> {
        let file = self.load()?;
        let recipes = self.recipes()?;
        Ok(file
            .removed
            .iter()
            .filter_map(|profile| {
                let folders: Vec<PathBuf> = left_to_free(self.owned_folders(profile), &file.profiles);
                if folders.is_empty() {
                    return None;
                }
                let kept_folder = profile.config_dir.clone().filter(|dir| dir.exists() && !folders.iter().any(|folder| dir.starts_with(folder)));
                Some(LeftBehind {
                    id: profile.id.clone(),
                    name: profile.name.clone(),
                    colour: profile.colour.clone(),
                    bytes: folders.iter().map(|folder| size_of(folder)).sum(),
                    sessions: if kept_folder.is_some() { 0 } else { sessions_of(profile, &recipes) },
                    kept_folder,
                })
            })
            .collect())
    }

    pub fn restore_removed(&self, id: &str) -> Result<Profile> {
        let file = self.load()?;
        let profile = file.removed[position(&file.removed, id)?].clone();
        self.restore_profile(profile.clone())?;
        Ok(profile)
    }

    /// Moves the folders Twiins made for a removed profile to the Trash, never straight to deletion.
    pub fn free_space(&self, id: &str) -> Result<()> {
        let file = self.load()?;
        let profile = file.removed[position(&file.removed, id)?].clone();
        let folders = left_to_free(self.owned_folders(&profile), &file.profiles);
        let in_use = self.system.processes().iter().any(|process| folders.iter().any(|folder| process.command.contains(&*folder.to_string_lossy())));
        if in_use {
            return Err(UserError::new("error_close_first").with("name", &profile.name).into());
        }
        for folder in &folders {
            self.system.trash(folder)?;
        }
        self.change(|file| {
            file.removed.retain(|old| old.id != id);
            Ok(())
        })
    }

    /// Puts back a profile that was just removed, pointing at the same folders.
    pub fn restore_profile(&self, profile: Profile) -> Result<()> {
        let _one_at_a_time = self.lock(COPIES_LOCK)?;
        self.change(|file| {
            if file.profiles.iter().any(|existing| existing.id == profile.id) {
                return Err(UserError::new("error_profile_exists").with("name", &profile.name).into());
            }
            ensure_own_folders(&profile, &file.profiles)?;
            file.removed.retain(|old| old.id != profile.id);
            file.profiles.push(profile.clone());
            Ok(())
        })?;
        if profile.last_opened_at > 0 { app_copy::expect(&self.root, &profile.id) } else { Ok(()) }
    }

    pub fn edit_profile(&self, id: &str, name: &str, colour: &str) -> Result<()> {
        self.change(|file| {
            let index = position(&file.profiles, id)?;
            file.profiles[index].name = name.to_string();
            file.profiles[index].colour = colour.to_string();
            Ok(())
        })
    }

    /// Points the profile at other folders. It opens with those folders named, unless they are the app's usual ones.
    pub fn set_folders(&self, id: &str, data_dir: PathBuf, config_dir: Option<PathBuf>) -> Result<()> {
        self.change(|file| {
            let index = position(&file.profiles, id)?;
            let recipe = self.recipe(&file.profiles[index].app)?;
            let others: Vec<Profile> = file.profiles.iter().filter(|p| p.id != id).cloned().collect();
            let config_dir = config_dir.filter(|_| recipe.supports_config_dir());
            self.check_folders(&recipe, &data_dir, config_dir.as_deref(), &others)?;
            std::fs::create_dir_all(&data_dir).with_context(|| format!("creating {}", data_dir.display()))?;
            let on_usual_folders = self.default_data_dir(&recipe).as_ref() == Some(&data_dir) && config_dir == self.default_config_dir(&recipe);
            let profile = &mut file.profiles[index];
            profile.data_dir = data_dir;
            profile.config_dir = config_dir;
            profile.adopted = on_usual_folders;
            Ok(())
        })
    }

    /// Gives the profile a new data folder and keeps its settings folder. The old data folder stays as it is.
    pub fn give_own_data_folder(&self, id: &str) -> Result<()> {
        self.change(|file| {
            let index = position(&file.profiles, id)?;
            let profile = &mut file.profiles[index];
            let recipe = self.recipe(&profile.app)?;
            let names = std::iter::once(id.to_string()).chain((2..).map(|copy| format!("{id}-{copy}")));
            let made = names.map(|name| self.new_folder(self.default_data_dir(&recipe), &name, "data")).find(|folder| !folder.exists()).expect("an unused folder name");
            std::fs::create_dir_all(&made).with_context(|| format!("creating {}", made.display()))?;
            profile.created_folders.push(made.clone());
            profile.data_dir = made;
            profile.adopted = false;
            Ok(())
        })
    }

    /// The app's usual data folder with settings that are not its usual ones: the installed app, opened on its own, never uses those.
    fn mixes_folders(&self, recipe: &Recipe, data_dir: &Path, config_dir: Option<&Path>) -> bool {
        let usual_config_dir = self.default_config_dir(recipe);
        self.default_data_dir(recipe).as_deref() == Some(data_dir) && config_dir.is_some() && config_dir != usual_config_dir.as_deref()
    }

    /// A window of its own on the app's usual settings, which keeps the app's usual window from being added.
    fn shadows_original(&self, recipe: &Recipe, profile: &Profile) -> bool {
        profile.config_dir.is_some() && profile.config_dir == self.default_config_dir(recipe) && Some(&profile.data_dir) != self.default_data_dir(recipe).as_ref()
    }

    /// Makes the profile the app's usual window. Its old data folder stays as it is.
    pub fn use_original(&self, id: &str) -> Result<()> {
        let _one_at_a_time = self.lock(COPIES_LOCK)?;
        let profile = self.closed_profile(id)?;
        let recipe = self.recipe(&profile.app)?;
        let in_use = app_copy::in_use(&self.root, id, &self.system.processes());
        if in_use {
            return Err(UserError::new("error_close_first").with("name", &profile.name).into());
        }
        let usual = self.default_data_dir(&recipe).ok_or_else(|| UserError::new("error_no_default_folder").with("app", &recipe.name))?;
        self.set_folders(id, usual, self.default_config_dir(&recipe))?;
        app_copy::remove(&self.root, id)
    }

    fn check_folders(&self, recipe: &Recipe, data_dir: &Path, config_dir: Option<&Path>, others: &[Profile]) -> Result<()> {
        if others.iter().any(|p| p.app == recipe.id && p.data_dir == data_dir) {
            return Err(UserError::new("error_folder_in_use").with("folder", data_dir.display()).into());
        }
        if self.mixes_folders(recipe, data_dir, config_dir) {
            return Err(UserError::new("error_mixed_folders").with("app", &recipe.name).into());
        }
        Ok(())
    }

    fn default_config_dir(&self, recipe: &Recipe) -> Option<PathBuf> {
        recipe.isolation.default_config_dir.as_deref().map(|dir| expand_home(dir, &self.system.home()))
    }

    pub fn front_window_pid(&self) -> Option<i32> {
        self.system.window_order().first().copied()
    }

    fn default_data_dir(&self, recipe: &Recipe) -> Option<PathBuf> {
        recipe.isolation.default_data_dir.as_deref().map(|dir| expand_home(dir, &self.system.home()))
    }

    fn launchable(&self, profile: &Profile) -> Result<(Recipe, InstalledApp)> {
        let recipe = self.recipe(&profile.app)?;
        let app = self.installed(&recipe).ok_or_else(|| UserError::new("error_app_missing").with("app", &recipe.name))?;
        if !profile.adopted && !profile.data_dir.is_dir() {
            return Err(UserError::new("error_folder_missing").with("name", &profile.name).into());
        }
        Ok((recipe, app))
    }

    /// Every reason a profile would fail to open or to sign in right now. Empty means all is well.
    pub fn health(&self) -> Result<Vec<UserError>> {
        let mut problems: Vec<UserError> = Vec::new();
        for profile in &self.load()?.profiles {
            let Err(error) = self.launchable(profile) else { continue };
            let problem = error.downcast::<UserError>()?;
            if !problems.contains(&problem) {
                problems.push(problem);
            }
        }
        if self.wants_links()? && !self.system.links_come_to_twiins()? {
            problems.push(UserError::new("health_links_taken"));
        }
        Ok(problems)
    }

    pub fn open(&self, id: &str) -> Result<Profile> {
        let _one_at_a_time = self.lock(COPIES_LOCK)?;
        let file = self.load()?;
        let profile = file.profiles[position(&file.profiles, id)?].clone();
        let (recipe, app) = self.launchable(&profile)?;
        self.remove_unused_copies(&file)?;
        match self.pid_of(&profile) {
            Some(pid) => self.system.bring_to_front(pid)?,
            None => {
                let (args, env) = launch_plan(&profile, &recipe);
                self.system.launch(&self.app_to_launch(&profile, &recipe, app)?, &args, &env)?;
            }
        }
        self.change(|file| {
            if let Some(opened) = file.profiles.iter_mut().find(|profile| profile.id == id) {
                opened.last_opened_at = now();
            }
            Ok(())
        })?;
        Ok(profile)
    }

    pub fn route(&self, scheme: &str) -> Result<Route> {
        let file = self.load()?;
        let recipes = self.recipes()?;
        let installed = self.system.installed_apps();
        let processes = self.system.processes();
        let order = self.system.window_order();
        let mut candidates = Vec::new();
        let mut fallback: Option<&Profile> = None;
        for profile in &file.profiles {
            let Some(recipe) = recipes.iter().find(|r| r.id == profile.app) else { continue };
            if !recipe.links.schemes.iter().any(|s| s == scheme) {
                continue;
            }
            let is_better_fallback = match fallback {
                None => true,
                Some(current) => profile.last_opened_at > current.last_opened_at,
            };
            if is_better_fallback {
                fallback = Some(profile);
            }
            let Some(app) = installed.iter().find(|a| a.bundle_id == recipe.bundle_id) else { continue };
            let executables = self.executables(profile, app);
            if let Some(pid) = running_pid(profile, recipe, &executables, &processes, self.default_data_dir(recipe).as_deref()) {
                candidates.push(Candidate {
                    profile_id: profile.id.clone(),
                    name: profile.name.clone(),
                    colour: profile.colour.clone(),
                    label: format!("{} {}", colour_dot(&profile.colour), profile.name),
                    pid,
                });
            }
        }
        let rank = |pid: i32| order.iter().position(|p| *p == pid).unwrap_or(usize::MAX);
        candidates.sort_by_key(|candidate| rank(candidate.pid));
        let texts = self.texts()?;
        let text = |key: &str| texts.get(key).cloned().unwrap_or_default();
        Ok(Route {
            candidates,
            fallback_profile_id: fallback.map(|p| p.id.clone()),
            texts: ChooserTexts { title: text("chooser_title"), detail: text("chooser_detail"), cancel: text("cancel") },
        })
    }
}

/// Sessions the app lists for the signed-in account, read from its own records. Nothing is written there.
fn listed_sessions(records: &Path, account: Option<&str>, key: &str) -> Vec<String> {
    let Some(account) = account else { return vec![] };
    let entries = |dir: &Path| std::fs::read_dir(dir).map(|e| e.flatten().map(|entry| entry.path()).collect::<Vec<_>>()).unwrap_or_default();
    entries(&records.join(account))
        .iter()
        .flat_map(|group| entries(group))
        .filter_map(|record| std::fs::read_to_string(record).ok())
        .filter_map(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .filter_map(|value| value.get(key)?.as_str().map(str::to_string))
        .filter(|session| !session.is_empty() && !session.contains(['/', '.']))
        .collect()
}

fn size_of(path: &Path) -> u64 {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => std::fs::read_dir(path).map(|entries| entries.flatten().map(|entry| size_of(&entry.path())).sum()).unwrap_or(0),
        Ok(meta) => meta.len(),
        Err(_) => 0,
    }
}

fn ensure_own_folders(profile: &Profile, others: &[Profile]) -> Result<()> {
    let folders = |p: &Profile| std::iter::once(p.data_dir.clone()).chain(p.config_dir.clone()).collect::<Vec<_>>();
    let taken: Vec<PathBuf> = others.iter().filter(|other| other.id != profile.id).flat_map(folders).collect();
    match folders(profile).iter().find(|folder| taken.contains(folder)) {
        Some(folder) => Err(UserError::new("error_folder_in_use").with("folder", folder.display()).into()),
        None => Ok(()),
    }
}

/// Folders still on disk that no profile on the list works in.
fn left_to_free(owned: Vec<PathBuf>, kept: &[Profile]) -> Vec<PathBuf> {
    let in_use = |folder: &Path| kept.iter().flat_map(|p| std::iter::once(&p.data_dir).chain(&p.config_dir)).any(|used| used.starts_with(folder));
    owned.into_iter().filter(|folder| folder.exists() && !in_use(folder)).collect()
}

fn sessions_of(profile: &Profile, recipes: &[Recipe]) -> usize {
    let folder = recipes.iter().find(|recipe| recipe.id == profile.app).and_then(|recipe| recipe.account_folder.sessions_folder.as_ref());
    profile.config_dir.as_ref().zip(folder).map_or(0, |(config_dir, folder)| count_sessions(&config_dir.join(folder)))
}

fn count_sessions(folder: &Path) -> usize {
    let entries = |dir: &Path| std::fs::read_dir(dir).map(|e| e.flatten().map(|entry| entry.path()).collect::<Vec<_>>()).unwrap_or_default();
    entries(folder)
        .iter()
        .filter(|project| project.is_dir())
        .flat_map(|project| entries(project))
        .filter(|file| file.extension().is_some_and(|extension| extension == "jsonl"))
        .count()
}

fn position(profiles: &[Profile], id: &str) -> Result<usize> {
    Ok(profiles.iter().position(|p| p.id == id).ok_or_else(|| UserError::new("error_profile_missing"))?)
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn expand_home(path: &str, home: &Path) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => PathBuf::from(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::Process;
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct FakeSystem {
        processes: Vec<Process>,
        window_order: Vec<i32>,
        launches: RefCell<Vec<(Vec<String>, BTreeMap<String, String>)>>,
        brought_to_front: RefCell<Vec<i32>>,
        quit: RefCell<Vec<i32>>,
        extra_apps: Vec<InstalledApp>,
        claude_version: Option<&'static str>,
        launched_apps: RefCell<Vec<PathBuf>>,
        copies_made: RefCell<Vec<AppCopy>>,
        keychain_shares: RefCell<Vec<(String, PathBuf, String)>>,
        keychain_refused: bool,
        copying_fails: bool,
        links_held: Cell<bool>,
        links_always_lost: bool,
        link_changes: RefCell<Vec<bool>>,
        home: Option<PathBuf>,
        trashed: RefCell<Vec<PathBuf>>,
    }

    thread_local! {
        static FAKE_HOME: PathBuf = std::env::temp_dir().join(format!("twiins-home-{}-{:?}", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
    }

    const CLAUDE: &str = "/Applications/Claude.app/Contents/MacOS/Claude";

    impl System for &FakeSystem {
        fn installed_apps(&self) -> Vec<InstalledApp> {
            let claude = InstalledApp {
                bundle_id: "com.anthropic.claudefordesktop".into(),
                name: "Claude".into(),
                path: "/Applications/Claude.app".into(),
                executable: CLAUDE.into(),
                version: Some(self.claude_version.unwrap_or("1.0").into()),
                electron: true,
            };
            std::iter::once(claude).chain(self.extra_apps.clone()).collect()
        }
        fn quit(&self, pid: i32) {
            self.quit.borrow_mut().push(pid);
        }
        fn processes(&self) -> Vec<Process> {
            self.processes.clone()
        }
        fn window_order(&self) -> Vec<i32> {
            self.window_order.clone()
        }
        fn launch(&self, app: &InstalledApp, args: &[String], env: &BTreeMap<String, String>) -> Result<()> {
            self.launched_apps.borrow_mut().push(app.path.clone());
            self.launches.borrow_mut().push((args.to_vec(), env.clone()));
            Ok(())
        }
        fn bring_to_front(&self, pid: i32) -> Result<()> {
            self.brought_to_front.borrow_mut().push(pid);
            Ok(())
        }
        fn copy_folder(&self, _from: &Path, to: &Path) -> Result<()> {
            Ok(std::fs::create_dir_all(to)?)
        }
        fn trash(&self, path: &Path) -> Result<()> {
            self.trashed.borrow_mut().push(path.to_path_buf());
            Ok(std::fs::remove_dir_all(path)?)
        }
        fn make_copy(&self, _source: &InstalledApp, copy: &AppCopy, _signing: &Path) -> Result<()> {
            if self.copying_fails {
                return Err(UserError::new("error_copy_failed").into());
            }
            std::fs::create_dir_all(copy.app_path.join("Contents/MacOS"))?;
            self.copies_made.borrow_mut().push(copy.clone());
            Ok(())
        }
        fn register_app(&self, _app_path: &Path) {}
        fn links_come_to_twiins(&self) -> Result<bool> {
            Ok(self.links_held.get())
        }
        fn route_links(&self, to_twiins: bool) -> Result<()> {
            self.link_changes.borrow_mut().push(to_twiins);
            self.links_held.set(to_twiins && !self.links_always_lost);
            Ok(())
        }
        fn share_keychain_items(&self, service: &str, copy: &InstalledApp, prompt: &system::KeychainPrompt) -> Result<()> {
            if self.keychain_refused {
                return Err(UserError::new("error_keychain_refused").into());
            }
            self.keychain_shares.borrow_mut().push((service.into(), copy.path.clone(), prompt.explanation.clone()));
            Ok(())
        }
        fn preferred_language(&self) -> String {
            "es-419".into()
        }
        fn home(&self) -> PathBuf {
            self.home.clone().unwrap_or_else(|| FAKE_HOME.with(PathBuf::clone))
        }
    }

    fn temp_root(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("twiins-core-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        root
    }

    fn new_profile<'a>(name: &'a str) -> NewProfile<'a> {
        NewProfile { app: "claude", name, colour: "orange", existing_data_dir: None, existing_config_dir: None }
    }

    #[test]
    fn new_profile_gets_its_own_folders_and_launches_with_them() {
        let system = FakeSystem::default();
        let root = temp_root("launch");
        let twiins = Twiins::with_root(&system, root.clone());
        let home = (&system).home();
        let profile = twiins.add_profile(new_profile("Personal")).unwrap();
        assert_eq!(profile.data_dir, home.join("Library/Application Support/Claude-personal"));
        assert_eq!(profile.config_dir, Some(home.join(".claude-personal")));
        assert!(profile.data_dir.is_dir() && home.join(".claude-personal").is_dir());
        assert!(!root.join("profiles").exists());

        twiins.open("personal").unwrap();
        let launches = system.launches.borrow();
        let (args, env) = &launches[0];
        assert_eq!(args, &vec![format!("--user-data-dir={}", profile.data_dir.display())]);
        assert_eq!(env["CLAUDE_CONFIG_DIR"], home.join(".claude-personal").to_string_lossy());
        std::fs::remove_dir_all(root).unwrap();
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn adopted_profile_points_at_existing_folders_and_launches_plainly() {
        let system = FakeSystem::default();
        let root = temp_root("adopt");
        let twiins = Twiins::with_root(&system, root.clone());
        let profile = twiins.adopt("claude", "Work", "blue").unwrap();
        assert_eq!(profile.data_dir, (&system).home().join("Library/Application Support/Claude"));
        assert!(twiins.adopt("claude", "Again", "blue").is_err());

        twiins.open("work").unwrap();
        let launches = system.launches.borrow();
        assert!(launches[0].0.is_empty() && launches[0].1.is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn running_copies_are_matched_to_profiles_and_ordered_by_window() {
        let root = temp_root("route");
        let setup = FakeSystem::default();
        let twiins = Twiins::with_root(&setup, root.clone());
        twiins.adopt("claude", "Work", "blue").unwrap();
        let personal = twiins.add_profile(new_profile("Personal")).unwrap();
        twiins.add_profile(new_profile("Personal 2")).unwrap();

        let system = FakeSystem {
            processes: vec![
                Process { pid: 10, command: CLAUDE.into() },
                Process { pid: 20, command: format!("{CLAUDE} --user-data-dir={}", personal.data_dir.display()) },
                Process { pid: 30, command: format!("{CLAUDE} Helper --type=renderer --user-data-dir=/elsewhere") },
                Process { pid: 40, command: format!("{CLAUDE} --user-data-dir=/unknown/copy") },
            ],
            window_order: vec![20, 10],
            ..Default::default()
        };
        let twiins = Twiins::with_root(&system, root.clone());
        let route = twiins.route("claude").unwrap();
        let ids: Vec<_> = route.candidates.iter().map(|c| (c.profile_id.as_str(), c.pid)).collect();
        assert_eq!(ids, vec![("personal", 20), ("work", 10)]);

        let statuses = twiins.profiles().unwrap();
        assert_eq!(statuses.iter().find(|s| s.profile.id == "personal-2").unwrap().pid, None);

        twiins.open("personal").unwrap();
        assert_eq!(*system.brought_to_front.borrow(), vec![20]);
        assert!(system.launches.borrow().is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn fallback_is_the_most_recently_opened_profile() {
        let system = FakeSystem::default();
        let root = temp_root("fallback");
        let twiins = Twiins::with_root(&system, root.clone());
        twiins.adopt("claude", "Work", "blue").unwrap();
        twiins.add_profile(new_profile("Personal")).unwrap();
        twiins.open("personal").unwrap();
        let route = twiins.route("claude").unwrap();
        assert!(route.candidates.is_empty());
        assert_eq!(route.fallback_profile_id.as_deref(), Some("personal"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn removed_profile_can_be_put_back_with_the_same_folders() {
        let system = FakeSystem::default();
        let root = temp_root("restore");
        let twiins = Twiins::with_root(&system, root.clone());
        let created = twiins.add_profile(new_profile("Personal")).unwrap();
        let removed = twiins.remove_profile("personal").unwrap();
        assert!(twiins.profiles().unwrap().is_empty());
        twiins.restore_profile(removed).unwrap();
        assert_eq!(twiins.profiles().unwrap()[0].profile, created);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn language_follows_the_system_until_the_user_chooses() {
        let system = FakeSystem::default();
        let root = temp_root("language");
        let twiins = Twiins::with_root(&system, root.clone());
        assert_eq!(twiins.language().unwrap(), "es");
        assert_eq!(twiins.route("claude").unwrap().texts.cancel, "Cancelar");
        twiins.set_language(Some("pt".into())).unwrap();
        assert_eq!(twiins.language().unwrap(), "pt");
        twiins.set_language(None).unwrap();
        assert_eq!(twiins.language().unwrap(), "es");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_profile_can_be_renamed_and_recoloured_without_moving_its_folders() {
        let system = FakeSystem::default();
        let root = temp_root("edit");
        let twiins = Twiins::with_root(&system, root.clone());
        let created = twiins.add_profile(new_profile("Personal")).unwrap();

        twiins.edit_profile("personal", "Home", "green").unwrap();

        let edited = &twiins.profiles().unwrap()[0].profile;
        assert_eq!((edited.name.as_str(), edited.colour.as_str()), ("Home", "green"));
        assert_eq!((&edited.id, &edited.data_dir), (&created.id, &created.data_dir));
        let missing = twiins.edit_profile("gone", "X", "red").unwrap_err();
        assert_eq!(missing.downcast_ref::<UserError>().unwrap().code, "error_profile_missing");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn health_check_names_each_profile_that_cannot_open() {
        let system = FakeSystem { links_held: Cell::new(true), ..Default::default() };
        let root = temp_root("health");
        let twiins = Twiins::with_root(&system, root.clone());
        let personal = twiins.add_profile(new_profile("Personal")).unwrap();
        twiins.add_profile(new_profile("Side")).unwrap();
        assert!(twiins.health().unwrap().is_empty());

        std::fs::remove_dir_all(&personal.data_dir).unwrap();

        let problems = twiins.health().unwrap();
        assert_eq!(problems.len(), 1);
        assert!(problems[0].message(&i18n::texts("en")).contains("Personal"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_profile_can_point_at_folders_the_user_already_has() {
        let system = FakeSystem::default();
        let root = temp_root("folders");
        let twiins = Twiins::with_root(&system, root.clone());
        twiins.adopt("claude", "Work", "blue").unwrap();
        twiins.add_profile(new_profile("Personal")).unwrap();
        let default_data = (&system).home().join("Library/Application Support/Claude");

        let taken = twiins.set_folders("personal", default_data, None).unwrap_err();
        assert_eq!(taken.downcast_ref::<UserError>().unwrap().code, "error_folder_in_use");

        twiins.set_folders("personal", root.join("mine/data"), Some(root.join("mine/config"))).unwrap();
        twiins.open("personal").unwrap();
        let launches = system.launches.borrow();
        assert_eq!(launches[0].0, vec![format!("--user-data-dir={}", root.join("mine/data").display())]);
        assert_eq!(launches[0].1["CLAUDE_CONFIG_DIR"], root.join("mine/config").to_string_lossy());
        let _ = std::fs::remove_dir_all(root);
    }

    fn write_state(data_dir: &Path, json: &str) {
        std::fs::create_dir_all(data_dir).unwrap();
        std::fs::write(data_dir.join("config.json"), json).unwrap();
    }

    #[test]
    fn profiles_warn_about_copies_that_need_attention() {
        let root = temp_root("warnings");
        let setup = FakeSystem::default();
        let twiins = Twiins::with_root(&setup, root.clone());
        let work = twiins.add_profile(new_profile("Work")).unwrap();
        let personal = twiins.add_profile(new_profile("Personal")).unwrap();
        let default_data = root.join("default");
        twiins.set_folders("work", default_data.clone(), work.config_dir.clone()).unwrap();
        write_state(&default_data, r#"{"lastKnownAccountUuid":"a-1","updaterRunningInstance":{"pid":10,"appVersion":"0.9"}}"#);
        write_state(&personal.data_dir, r#"{"lastKnownAccountUuid":"a-1","updaterStagedPayloadKind":{"version":"1.1"}}"#);

        let system = FakeSystem {
            processes: vec![Process { pid: 10, command: format!("{CLAUDE} --user-data-dir={}", default_data.display()) }],
            ..Default::default()
        };
        let statuses = Twiins::with_root(&system, root.clone()).profiles().unwrap();
        assert!(statuses[0].needs_reopen && statuses[0].warnings[0].message.contains("0.9"), "{:?}", statuses[0].warnings);
        assert_eq!(statuses[1].warnings.len(), 2, "{:?}", statuses[1].warnings);
        assert!(statuses[1].warnings[1].message.contains("Work") && !statuses[1].needs_reopen);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn starting_over_empties_only_folders_twiins_created() {
        let root = temp_root("start-over");
        let system = FakeSystem::default();
        let twiins = Twiins::with_root(&system, root.clone());
        let created = twiins.add_profile(new_profile("Personal")).unwrap();
        let external = root.join("outside");
        twiins.add_profile(NewProfile { existing_data_dir: Some(external.clone()), ..new_profile("Existing") }).unwrap();
        std::fs::write(created.data_dir.join("Cookies"), "x").unwrap();
        std::fs::write(external.join("Cookies"), "x").unwrap();

        twiins.start_over("personal").unwrap();
        assert!(created.data_dir.is_dir() && !created.data_dir.join("Cookies").exists());

        let refused = twiins.start_over("existing").unwrap_err();
        assert_eq!(refused.downcast_ref::<UserError>().unwrap().code, "error_not_twiins_folders");
        assert!(external.join("Cookies").exists());

        let backup = twiins.back_up("personal", &root.join("backups")).unwrap();
        assert_eq!(backup, root.join("backups/Personal backup"));
        assert_eq!(twiins.back_up("personal", &root.join("backups")).unwrap(), root.join("backups/Personal backup 2"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn only_tested_apps_can_get_profiles() {
        let system = FakeSystem::default();
        let root = temp_root("ready");
        let twiins = Twiins::with_root(&system, root.clone());
        let apps = twiins.supported_apps().unwrap();
        assert_eq!(apps[0].recipe_id, "claude");
        assert_eq!(apps[0].availability, Availability::Ready);
        for app in apps.iter().filter(|app| app.availability != Availability::Ready) {
            let attempt = twiins.add_profile(NewProfile { app: &app.recipe_id, ..new_profile("Nope") });
            assert!(attempt.is_err(), "{} should not be offered", app.recipe_id);
        }
        let _ = std::fs::remove_dir_all(root);
    }

    const COPY_OF_PERSONAL: &str = "apps/personal/Claude Personal.app";

    #[test]
    fn extra_accounts_open_from_their_own_copy_and_the_main_one_from_the_app() {
        let system = FakeSystem::default();
        let root = temp_root("own-copy");
        let twiins = Twiins::with_root(&system, root.clone());
        twiins.adopt("claude", "Work", "blue").unwrap();
        let personal = twiins.add_profile(NewProfile { colour: "yellow", ..new_profile("personal") }).unwrap();

        twiins.open("personal").unwrap();
        twiins.open("work").unwrap();

        let copies = system.copies_made.borrow();
        assert_eq!(copies.len(), 1);
        assert_eq!(copies[0].display_name, "Claude personal");
        assert_eq!(copies[0].bundle_id, "dev.twiins.copy.claude.personal");
        assert_eq!((copies[0].colour.as_str(), copies[0].letter.as_str()), ("yellow", "P"));
        assert_eq!(*system.launched_apps.borrow(), vec![root.join("apps/personal/Claude personal.app"), "/Applications/Claude.app".into()]);
        assert_eq!(system.launches.borrow()[0].0, vec![format!("--user-data-dir={}", personal.data_dir.display())]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_copy_carries_its_accounts_folders_so_it_opens_right_from_the_dock() {
        let system = FakeSystem::default();
        let root = temp_root("copy-carries-folders");
        let twiins = Twiins::with_root(&system, root.clone());
        let personal = twiins.add_profile(new_profile("personal")).unwrap();

        twiins.open("personal").unwrap();

        let copy = &system.copies_made.borrow()[0];
        assert_eq!(copy.launch_args, vec![format!("--user-data-dir={}", personal.data_dir.display())]);
        assert_eq!(copy.launch_env["CLAUDE_CONFIG_DIR"], personal.config_dir.unwrap().to_string_lossy());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_copy_made_before_it_carried_its_folders_is_remade() {
        let system = FakeSystem::default();
        let root = temp_root("copy-without-folders");
        let twiins = Twiins::with_root(&system, root.clone());
        twiins.add_profile(new_profile("personal")).unwrap();
        twiins.open("personal").unwrap();
        let record = root.join("apps/personal/copy.json");
        let mut old: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&record).unwrap()).unwrap();
        old.as_object_mut().unwrap().retain(|key, _| !key.starts_with("launch_"));
        std::fs::write(&record, old.to_string()).unwrap();

        twiins.open("personal").unwrap();

        assert_eq!(system.copies_made.borrow().len(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_new_copy_asks_once_to_use_the_apps_saved_sign_in() {
        let root = temp_root("keychain-share");
        let system = FakeSystem::default();
        let twiins = Twiins::with_root(&system, root.clone());
        twiins.adopt("claude", "Work", "blue").unwrap();
        twiins.add_profile(new_profile("Personal")).unwrap();

        twiins.open("personal").unwrap();
        twiins.open("personal").unwrap();
        twiins.open("work").unwrap();

        let shares = system.keychain_shares.borrow();
        assert_eq!(shares.len(), 1);
        let (service, app, explanation) = &shares[0];
        assert_eq!(service, "Claude Safe Storage");
        assert_eq!(app, &root.join(COPY_OF_PERSONAL));
        assert!(explanation.contains("Claude Personal") && explanation.contains("Permitir siempre"), "{explanation}");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_copy_remade_after_an_update_asks_again() {
        let root = temp_root("keychain-remake");
        let before = FakeSystem::default();
        Twiins::with_root(&before, root.clone()).add_profile(new_profile("Personal")).unwrap();
        Twiins::with_root(&before, root.clone()).open("personal").unwrap();

        let updated = FakeSystem { claude_version: Some("2.0"), ..Default::default() };
        Twiins::with_root(&updated, root.clone()).open("personal").unwrap();

        assert_eq!(updated.keychain_shares.borrow().len(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_refused_keychain_request_still_opens_the_copy() {
        let root = temp_root("keychain-refused");
        let system = FakeSystem { keychain_refused: true, ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());
        twiins.add_profile(new_profile("Personal")).unwrap();

        twiins.open("personal").unwrap();

        assert_eq!(*system.launched_apps.borrow(), vec![root.join(COPY_OF_PERSONAL)]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_profile_on_the_apps_usual_folder_keeps_using_the_app() {
        let root = temp_root("usual-folder");
        let system = FakeSystem { home: Some(root.join("home")), ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());
        let usual = root.join("home/Library/Application Support/Claude");
        twiins.add_profile(NewProfile { existing_data_dir: Some(usual), ..new_profile("Northwind") }).unwrap();

        twiins.open("northwind").unwrap();

        assert!(system.copies_made.borrow().is_empty());
        assert_eq!(*system.launched_apps.borrow(), vec![PathBuf::from("/Applications/Claude.app")]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_copy_is_remade_only_after_the_app_updates_or_the_profile_changes() {
        let root = temp_root("remake");
        let before = FakeSystem::default();
        let twiins = Twiins::with_root(&before, root.clone());
        twiins.add_profile(new_profile("Personal")).unwrap();
        twiins.open("personal").unwrap();
        twiins.open("personal").unwrap();
        assert_eq!(before.copies_made.borrow().len(), 1);

        let updated = FakeSystem { claude_version: Some("2.0"), ..Default::default() };
        let twiins = Twiins::with_root(&updated, root.clone());
        twiins.open("personal").unwrap();
        assert_eq!(updated.copies_made.borrow().len(), 1);

        twiins.edit_profile("personal", "Home", "green").unwrap();
        twiins.open("personal").unwrap();
        let copies = updated.copies_made.borrow();
        assert_eq!((copies[1].display_name.as_str(), copies[1].colour.as_str()), ("Claude Home", "green"));
        assert!(!root.join(COPY_OF_PERSONAL).exists());
        assert!(root.join("apps/personal/Claude Home.app").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_running_copy_belongs_to_its_profile_and_is_brought_forward() {
        let root = temp_root("copy-running");
        let setup = FakeSystem::default();
        let twiins = Twiins::with_root(&setup, root.clone());
        let personal = twiins.add_profile(new_profile("Personal")).unwrap();
        twiins.open("personal").unwrap();

        let executable = root.join(COPY_OF_PERSONAL).join("Contents/MacOS/Claude");
        let system = FakeSystem {
            processes: vec![Process { pid: 50, command: format!("{} --user-data-dir={}", executable.display(), personal.data_dir.display()) }],
            ..Default::default()
        };
        let twiins = Twiins::with_root(&system, root.clone());
        assert_eq!(twiins.route("claude").unwrap().candidates[0].pid, 50);

        twiins.edit_profile("personal", "Home", "green").unwrap();
        twiins.open("personal").unwrap();
        assert_eq!(*system.brought_to_front.borrow(), vec![50]);
        assert!(system.copies_made.borrow().is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn removing_a_profile_removes_its_copy_of_the_app() {
        let system = FakeSystem::default();
        let root = temp_root("remove-copy");
        let twiins = Twiins::with_root(&system, root.clone());
        twiins.add_profile(new_profile("Personal")).unwrap();
        twiins.open("personal").unwrap();
        assert!(root.join(COPY_OF_PERSONAL).exists());

        twiins.remove_profile("personal").unwrap();
        assert!(!root.join("apps/personal").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_copy_still_open_is_kept_until_it_closes() {
        let root = temp_root("remove-open-copy");
        let setup = FakeSystem::default();
        let twiins = Twiins::with_root(&setup, root.clone());
        let personal = twiins.add_profile(new_profile("Personal")).unwrap();
        twiins.add_profile(new_profile("Other")).unwrap();
        twiins.open("personal").unwrap();

        let executable = root.join(COPY_OF_PERSONAL).join("Contents/MacOS/Claude");
        let open = FakeSystem {
            processes: vec![Process { pid: 50, command: format!("{} --user-data-dir={}", executable.display(), personal.data_dir.display()) }],
            ..Default::default()
        };
        Twiins::with_root(&open, root.clone()).remove_profile("personal").unwrap();
        assert!(root.join(COPY_OF_PERSONAL).exists());

        let closed = FakeSystem::default();
        Twiins::with_root(&closed, root.clone()).open("other").unwrap();
        assert!(!root.join("apps/personal").exists());
        assert!(root.join("apps/other").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_copy_opened_outside_twiins_is_not_remade_under_it() {
        let root = temp_root("copy-outside");
        let setup = FakeSystem::default();
        Twiins::with_root(&setup, root.clone()).add_profile(new_profile("Personal")).unwrap();
        Twiins::with_root(&setup, root.clone()).open("personal").unwrap();

        let executable = root.join(COPY_OF_PERSONAL).join("Contents/MacOS/Claude");
        let updated_while_open = FakeSystem {
            claude_version: Some("2.0"),
            processes: vec![Process { pid: 60, command: executable.display().to_string() }],
            ..Default::default()
        };
        Twiins::with_root(&updated_while_open, root.clone()).open("personal").unwrap();
        assert!(updated_while_open.copies_made.borrow().is_empty());
        assert_eq!(*updated_while_open.launched_apps.borrow(), vec![root.join(COPY_OF_PERSONAL)]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_copy_made_by_an_older_twiins_is_remade() {
        let root = temp_root("older-copy");
        let system = FakeSystem::default();
        let twiins = Twiins::with_root(&system, root.clone());
        twiins.add_profile(new_profile("Personal")).unwrap();
        twiins.open("personal").unwrap();
        let record = root.join("apps/personal/copy.json");
        let mut older: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&record).unwrap()).unwrap();
        older.as_object_mut().unwrap().remove("layout");
        std::fs::write(&record, older.to_string()).unwrap();

        twiins.open("personal").unwrap();
        assert_eq!(system.copies_made.borrow().len(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn fresh_home(system: &FakeSystem) -> PathBuf {
        let home = system.home();
        let _ = std::fs::remove_dir_all(&home);
        home
    }

    #[test]
    fn a_new_profile_never_takes_folders_that_already_exist() {
        let system = FakeSystem::default();
        let root = temp_root("taken-folders");
        let home = fresh_home(&system);
        std::fs::create_dir_all(home.join(".claude-acme")).unwrap();
        std::fs::write(home.join(".claude-acme/keep.txt"), "mine").unwrap();
        let twiins = Twiins::with_root(&system, root.clone());

        let profile = twiins.add_profile(new_profile("Acme")).unwrap();
        assert_eq!(profile.id, "acme-2");
        assert_eq!(profile.config_dir, Some(home.join(".claude-acme-2")));
        assert_eq!(std::fs::read_to_string(home.join(".claude-acme/keep.txt")).unwrap(), "mine");
        std::fs::remove_dir_all(root).unwrap();
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn each_new_profile_tells_claude_where_its_sessions_are() {
        let system = FakeSystem::default();
        let root = temp_root("instructions");
        let home = fresh_home(&system);
        let twiins = Twiins::with_root(&system, root.clone());
        let own = root.join("own-config");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("CLAUDE.md"), "my rules").unwrap();

        twiins.add_profile(new_profile("Acme")).unwrap();
        twiins.add_profile(NewProfile { existing_config_dir: Some(own.clone()), ..new_profile("Mine") }).unwrap();

        let note = std::fs::read_to_string(home.join(".claude-acme/CLAUDE.md")).unwrap();
        assert!(note.contains("# Twiins profile: Acme"));
        assert!(note.contains("`~/.claude-acme/projects/`"));
        assert!(note.contains("not in `~/.claude`"));
        assert_eq!(std::fs::read_to_string(own.join("CLAUDE.md")).unwrap(), "my rules");
        std::fs::remove_dir_all(root).unwrap();
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn each_profile_gets_a_terminal_command_for_its_folder() {
        use std::os::unix::fs::PermissionsExt;
        let system = FakeSystem::default();
        let root = temp_root("commands");
        let home = fresh_home(&system);
        let bin = home.join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("claude-mine"), "#!/bin/sh\necho mine\n").unwrap();
        let twiins = Twiins::with_root(&system, root.clone());

        twiins.adopt("claude", "Work", "blue").unwrap();
        twiins.add_profile(new_profile("Acme")).unwrap();
        twiins.add_profile(new_profile("Mine")).unwrap();

        let acme = std::fs::read_to_string(bin.join("claude-acme")).unwrap();
        assert!(acme.contains("CLAUDE_CONFIG_DIR=\"$HOME/.claude-acme\" exec claude \"$@\""));
        assert_eq!(std::fs::metadata(bin.join("claude-acme")).unwrap().permissions().mode() & 0o777, 0o755);
        assert!(!bin.join("claude-work").exists(), "the original account already opens with claude");
        assert!(!bin.join("claude").exists());
        assert_eq!(twiins.profiles().unwrap()[0].command, Some(TerminalCommand { name: "claude".into(), taken: false, usual: true }));

        std::fs::write(bin.join("claude-work"), "#!/bin/sh\n# Created by Twiins for the profile \"Work\".\n").unwrap();
        twiins.sync_terminal_commands().unwrap();
        assert!(!bin.join("claude-work").exists(), "one left by an older version goes away");

        assert_eq!(std::fs::read_to_string(bin.join("claude-mine")).unwrap(), "#!/bin/sh\necho mine\n");

        twiins.remove_profile("acme").unwrap();
        twiins.remove_profile("mine").unwrap();
        assert!(!bin.join("claude-acme").exists());
        assert!(bin.join("claude-mine").exists());
        std::fs::remove_dir_all(root).unwrap();
        std::fs::remove_dir_all(home).unwrap();
    }


    #[test]
    fn removing_a_profile_never_touches_its_folders_and_lists_them_as_space_to_free() {
        let system = FakeSystem::default();
        let root = temp_root("left-behind");
        let home = fresh_home(&system);
        let twiins = Twiins::with_root(&system, root.clone());
        let acme = twiins.add_profile(new_profile("Acme")).unwrap();
        let sessions = home.join(".claude-acme/projects/-Users-me-work");
        std::fs::create_dir_all(&sessions).unwrap();
        std::fs::write(sessions.join("one.jsonl"), "{}").unwrap();
        std::fs::write(sessions.join("two.jsonl"), "{}").unwrap();
        let external = root.join("outside");
        twiins.add_profile(NewProfile { existing_data_dir: Some(external.clone()), existing_config_dir: Some(external.clone()), ..new_profile("Existing") }).unwrap();
        twiins.adopt("claude", "Work", "blue").unwrap();

        twiins.remove_profile("acme").unwrap();
        twiins.remove_profile("existing").unwrap();
        twiins.remove_profile("work").unwrap();

        assert!(acme.data_dir.is_dir() && home.join(".claude-acme/projects").is_dir() && external.is_dir());
        assert!(system.trashed.borrow().is_empty());
        let space = twiins.space().unwrap();
        assert_eq!(space.len(), 1);
        assert_eq!((space[0].id.as_str(), space[0].name.as_str(), space[0].sessions), ("acme", "Acme", 2));
        assert!(space[0].bytes > 0);
        std::fs::remove_dir_all(root).unwrap();
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_removed_profile_comes_back_with_its_folders_and_command() {
        let system = FakeSystem::default();
        let root = temp_root("bring-back");
        let home = fresh_home(&system);
        let twiins = Twiins::with_root(&system, root.clone());
        let acme = twiins.add_profile(new_profile("Acme")).unwrap();
        twiins.remove_profile("acme").unwrap();
        assert!(!home.join(".local/bin/claude-acme").exists());

        twiins.restore_removed("acme").unwrap();
        assert_eq!(twiins.profiles().unwrap()[0].profile, acme);
        assert!(twiins.space().unwrap().is_empty());
        assert!(home.join(".local/bin/claude-acme").exists());

        twiins.remove_profile("acme").unwrap();
        twiins.restore_profile(acme).unwrap();
        assert!(twiins.space().unwrap().is_empty());
        std::fs::remove_dir_all(root).unwrap();
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn freeing_space_moves_only_the_folders_twiins_made_to_the_trash() {
        let system = FakeSystem::default();
        let root = temp_root("free");
        let home = fresh_home(&system);
        let twiins = Twiins::with_root(&system, root.clone());
        let acme = twiins.add_profile(new_profile("Acme")).unwrap();
        let older = Profile { id: "older".into(), data_dir: root.join("profiles/older/data"), config_dir: Some(root.join("profiles/older/config")), created_folders: vec![], ..acme.clone() };
        std::fs::create_dir_all(&older.data_dir).unwrap();
        twiins.restore_profile(older).unwrap();
        twiins.remove_profile("acme").unwrap();
        twiins.remove_profile("older").unwrap();

        twiins.free_space("acme").unwrap();
        twiins.free_space("older").unwrap();
        assert_eq!(*system.trashed.borrow(), vec![acme.data_dir.clone(), home.join(".claude-acme"), root.join("profiles/older")]);
        assert!(twiins.space().unwrap().is_empty());
        let unknown = twiins.free_space("acme").unwrap_err();
        assert_eq!(unknown.downcast_ref::<UserError>().unwrap().code, "error_profile_missing");
        std::fs::remove_dir_all(root).unwrap();
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn reopening_a_window_opened_from_the_dock_first_carries_its_sessions_over() {
        let root = temp_root("carry");
        let system = FakeSystem { processes: vec![Process { pid: 7, command: CLAUDE.into() }], ..Default::default() };
        let home = fresh_home(&system);
        let twiins = Twiins::with_root(&system, root.clone());
        let usual_data = home.join("Library/Application Support/Claude");
        let northwind_config = add_mixed_profile(&twiins, &home).config_dir.unwrap();
        write_state(&usual_data, r#"{"lastKnownAccountUuid":"northwind-account"}"#);
        let record = |account: &str, name: &str, session: &str| {
            let folder = usual_data.join("claude-code-sessions").join(account).join("org");
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(name), format!(r#"{{"cliSessionId":"{session}","title":"x"}}"#)).unwrap();
        };
        record("northwind-account", "local_a.json", "today");
        record("northwind-account", "local_b.json", "both");
        record("other-account", "local_c.json", "personal");
        let write = |path: PathBuf, text: &str| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        let usual_sessions = home.join(".claude/projects/-work");
        write(usual_sessions.join("today.jsonl"), "today's work");
        write(usual_sessions.join("today/tool-results/r.txt"), "result");
        write(usual_sessions.join("both.jsonl"), "newer lines");
        write(usual_sessions.join("personal.jsonl"), "someone else");
        write(northwind_config.join("projects/-work/both.jsonl"), "older lines");

        assert!(twiins.profiles().unwrap()[0].needs_reopen);
        let plan = twiins.sessions_to_carry("mixed").unwrap().expect("the window runs on another folder");
        assert_eq!((plan.from.as_str(), plan.to.as_str(), plan.sessions, plan.in_both), ("~/.claude", "~/.claude-mixed", 1, 1));

        assert_eq!(twiins.carry_sessions("mixed").unwrap(), 1);
        let northwind_sessions = northwind_config.join("projects/-work");
        assert_eq!(std::fs::read_to_string(northwind_sessions.join("today.jsonl")).unwrap(), "today's work");
        assert_eq!(std::fs::read_to_string(northwind_sessions.join("today/tool-results/r.txt")).unwrap(), "result");
        assert_eq!(std::fs::read_to_string(northwind_sessions.join("both.jsonl")).unwrap(), "older lines");
        assert!(!northwind_sessions.join("personal.jsonl").exists());
        assert!(usual_sessions.join("today.jsonl").exists());
        assert_eq!(twiins.sessions_to_carry("mixed").unwrap().unwrap().sessions, 0);
        std::fs::remove_dir_all(root).unwrap();
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_window_on_its_own_folder_has_nothing_to_carry() {
        let root = temp_root("no-carry");
        let system = FakeSystem::default();
        let home = fresh_home(&system);
        let twiins = Twiins::with_root(&system, root.clone());
        twiins.add_profile(new_profile("Acme")).unwrap();
        assert!(twiins.sessions_to_carry("acme").unwrap().is_none());
        std::fs::remove_dir_all(root).unwrap();
        std::fs::remove_dir_all(home).unwrap();
    }

    /// A root where the profile "Personal" was opened once, so its copy exists.
    fn root_with_a_copy(label: &str) -> PathBuf {
        let root = temp_root(label);
        let system = FakeSystem::default();
        let twiins = Twiins::with_root(&system, root.clone());
        twiins.add_profile(new_profile("Personal")).unwrap();
        twiins.open("personal").unwrap();
        root
    }

    fn forget_the_copys_folders(root: &Path) {
        let record = root.join("apps/personal/copy.json");
        let mut old: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&record).unwrap()).unwrap();
        old.as_object_mut().unwrap().retain(|key, _| !key.starts_with("launch_"));
        std::fs::write(&record, old.to_string()).unwrap();
    }

    fn folder_identity(path: &Path) -> u64 {
        std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(path).unwrap())
    }

    #[test]
    fn a_copy_without_its_folders_is_repaired_without_opening_the_account_or_asking_for_anything() {
        let root = root_with_a_copy("repair");
        forget_the_copys_folders(&root);
        let system = FakeSystem::default();
        let twiins = Twiins::with_root(&system, root.clone());

        twiins.repair_copies().unwrap();
        twiins.repair_copies().unwrap();

        assert_eq!(system.copies_made.borrow().len(), 1);
        assert!(system.launches.borrow().is_empty() && system.keychain_shares.borrow().is_empty());
        twiins.open("personal").unwrap();
        assert_eq!(system.copies_made.borrow().len(), 1);
        assert_eq!(system.keychain_shares.borrow().len(), 1, "the question waits until the account is opened from Twiins");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_copy_in_use_is_repaired_once_it_closes() {
        let root = root_with_a_copy("repair-in-use");
        forget_the_copys_folders(&root);
        let executable = root.join(COPY_OF_PERSONAL).join("Contents/MacOS/Claude");
        let open = FakeSystem { processes: vec![Process { pid: 60, command: executable.display().to_string() }], ..Default::default() };
        Twiins::with_root(&open, root.clone()).repair_copies().unwrap();
        assert!(open.copies_made.borrow().is_empty());

        let closed = FakeSystem::default();
        Twiins::with_root(&closed, root.clone()).repair_copies().unwrap();
        assert_eq!(closed.copies_made.borrow().len(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn repairing_never_makes_a_copy_for_an_account_that_was_never_opened() {
        let root = temp_root("repair-unopened");
        let system = FakeSystem::default();
        let twiins = Twiins::with_root(&system, root.clone());
        twiins.add_profile(new_profile("Personal")).unwrap();
        twiins.repair_copies().unwrap();
        assert!(system.copies_made.borrow().is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_copy_follows_its_account_to_other_folders() {
        let root = root_with_a_copy("repair-moved");
        let system = FakeSystem::default();
        let twiins = Twiins::with_root(&system, root.clone());
        twiins.set_folders("personal", root.join("moved/data"), Some(root.join("moved/config"))).unwrap();

        twiins.repair_copies().unwrap();

        assert_eq!(system.copies_made.borrow()[0].launch_args, vec![format!("--user-data-dir={}", root.join("moved/data").display())]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn renaming_keeps_the_same_copy_folder_so_the_dock_can_follow_it() {
        let root = root_with_a_copy("rename-copy");
        let before = folder_identity(&root.join(COPY_OF_PERSONAL));
        let system = FakeSystem::default();
        let twiins = Twiins::with_root(&system, root.clone());
        twiins.edit_profile("personal", "Home", "green").unwrap();

        twiins.repair_copies().unwrap();

        assert!(!root.join(COPY_OF_PERSONAL).exists());
        assert_eq!(folder_identity(&root.join("apps/personal/Claude Home.app")), before);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_copy_that_cannot_be_remade_leaves_the_previous_one_in_place() {
        let root = root_with_a_copy("failed-remake");
        let system = FakeSystem { claude_version: Some("2.0"), copying_fails: true, ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());
        assert!(twiins.repair_copies().is_err());
        assert!(root.join(COPY_OF_PERSONAL).join("Contents/MacOS").is_dir());
        assert!(app_copy::built(&root, "personal").is_some());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn undoing_a_removal_brings_the_copy_back() {
        let root = root_with_a_copy("undo-copy");
        let system = FakeSystem::default();
        let twiins = Twiins::with_root(&system, root.clone());
        let removed = twiins.remove_profile("personal").unwrap();
        twiins.restore_profile(removed).unwrap();

        twiins.repair_copies().unwrap();

        assert!(root.join(COPY_OF_PERSONAL).is_dir());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_copy_opened_on_another_accounts_folder_is_reported_and_closed_before_reopening() {
        let root = root_with_a_copy("astray");
        let executable = root.join(COPY_OF_PERSONAL).join("Contents/MacOS/Claude");
        let system = FakeSystem { processes: vec![Process { pid: 60, command: executable.display().to_string() }], ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());

        let status = twiins.profiles().unwrap().remove(0);
        assert_eq!(status.pid, Some(60));
        assert!(status.needs_reopen && status.warnings[0].message.contains("datos de otra cuenta"), "{:?}", status.warnings);
        assert!(twiins.route("claude").unwrap().candidates.is_empty(), "a sign-in there would land in the other account");
        assert_eq!(twiins.quit("personal").unwrap(), Some(60));
        assert_eq!(*system.quit.borrow(), vec![60]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_copy_still_on_the_folder_its_account_left_is_reported() {
        let root = root_with_a_copy("astray-moved");
        let executable = root.join(COPY_OF_PERSONAL).join("Contents/MacOS/Claude");
        let system = FakeSystem {
            processes: vec![Process { pid: 60, command: format!("{} --user-data-dir=/old/folder", executable.display()) }],
            ..Default::default()
        };
        assert!(Twiins::with_root(&system, root.clone()).profiles().unwrap()[0].needs_reopen);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn mixed_profile(home: &Path) -> NewProfile<'static> {
        NewProfile {
            existing_data_dir: Some(home.join("Library/Application Support/Claude")),
            existing_config_dir: Some(home.join(".claude-mixed")),
            ..new_profile("Mixed")
        }
    }

    #[test]
    fn the_apps_usual_data_folder_cannot_go_with_other_settings() {
        let root = temp_root("no-mixing");
        let home = root.join("home");
        let system = FakeSystem { home: Some(home.clone()), ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());
        let code = |failure: anyhow::Error| failure.downcast_ref::<UserError>().unwrap().code;

        assert_eq!(code(twiins.add_profile(mixed_profile(&home)).unwrap_err()), "error_mixed_folders");
        twiins.add_profile(new_profile("Personal")).unwrap();
        let mixed = mixed_profile(&home);
        assert_eq!(code(twiins.set_folders("personal", mixed.existing_data_dir.unwrap(), mixed.existing_config_dir).unwrap_err()), "error_mixed_folders");

        let usual = NewProfile { existing_config_dir: None, ..mixed_profile(&home) };
        assert_eq!(twiins.add_profile(usual).unwrap().config_dir, Some(home.join(".claude")));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_profile_that_already_mixes_folders_is_warned_about_even_when_closed() {
        let root = temp_root("mixed-closed");
        let home = root.join("home");
        let system = FakeSystem { home: Some(home.clone()), ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());
        add_mixed_profile(&twiins, &home);

        let status = twiins.profiles().unwrap().remove(0);
        assert_eq!((status.pid, status.needs_reopen, status.warnings.len()), (None, false, 1));
        assert!(status.warnings[0].message.contains("Dock"), "{:?}", status.warnings);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_open_profile_that_mixes_folders_is_told_the_cause() {
        let root = temp_root("mixed-open");
        let home = root.join("home");
        let system = FakeSystem {
            home: Some(home.clone()),
            processes: vec![Process { pid: 7, command: "/Applications/Claude.app/Contents/MacOS/Claude".into() }].into(),
            ..Default::default()
        };
        let twiins = Twiins::with_root(&system, root.clone());
        add_mixed_profile(&twiins, &home);

        let status = twiins.profiles().unwrap().remove(0);

        let codes: Vec<_> = status.warnings.iter().map(|warning| warning.code).collect();
        assert_eq!((status.pid, status.needs_reopen, codes), (Some(7), true, vec!["warning_mixed_folders"]));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Profiles like this can no longer be made, but older versions of Twiins allowed them.
    fn add_mixed_profile(twiins: &Twiins<&FakeSystem>, home: &Path) -> Profile {
        let mixed = mixed_profile(home);
        let profile = twiins.add_profile(new_profile(mixed.name)).unwrap();
        let profile = Profile { data_dir: mixed.existing_data_dir.unwrap(), config_dir: mixed.existing_config_dir, created_folders: vec![], ..profile };
        twiins.remove_profile(&profile.id).unwrap();
        twiins.restore_profile(profile.clone()).unwrap();
        profile
    }

    #[test]
    fn sign_in_links_come_to_twiins_once_there_are_two_accounts_and_go_back_with_one() {
        let root = temp_root("links-second-account");
        let system = FakeSystem::default();
        let twiins = Twiins::with_root(&system, root.clone());
        let mut watch = LinkWatch::default();
        twiins.adopt("claude", "Work", "blue").unwrap();
        twiins.keep_links(&mut watch).unwrap();
        assert!(system.link_changes.borrow().is_empty());

        twiins.add_profile(new_profile("Personal")).unwrap();
        twiins.keep_links(&mut watch).unwrap();
        twiins.keep_links(&mut watch).unwrap();
        assert_eq!(*system.link_changes.borrow(), vec![true]);

        twiins.remove_profile("personal").unwrap();
        twiins.keep_links(&mut watch).unwrap();
        assert_eq!(*system.link_changes.borrow(), vec![true, false]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn switching_sign_in_links_off_is_respected() {
        let root = temp_root("links-off");
        let system = FakeSystem::default();
        let twiins = Twiins::with_root(&system, root.clone());
        twiins.adopt("claude", "Work", "blue").unwrap();
        twiins.add_profile(new_profile("Personal")).unwrap();
        twiins.set_link_routing(true).unwrap();
        twiins.set_link_routing(false).unwrap();

        twiins.keep_links(&mut LinkWatch::default()).unwrap();

        assert!(!system.links_held.get());
        assert!(twiins.health().unwrap().is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn links_the_app_takes_back_when_it_starts_are_recovered_every_time() {
        let root = temp_root("links-recovered");
        let system = FakeSystem::default();
        let twiins = Twiins::with_root(&system, root.clone());
        twiins.set_link_routing(true).unwrap();
        let mut watch = LinkWatch::default();
        for _ in 0..50 {
            system.links_held.set(false);
            twiins.keep_links(&mut watch).unwrap();
            assert!(system.links_held.get());
            for _ in 0..20 {
                twiins.keep_links(&mut watch).unwrap();
            }
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn links_another_app_never_lets_go_of_are_given_up_and_reported() {
        let root = temp_root("links-lost");
        let system = FakeSystem { links_always_lost: true, ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());
        twiins.adopt("claude", "Work", "blue").unwrap();
        twiins.add_profile(new_profile("Personal")).unwrap();
        let mut watch = LinkWatch::default();
        for _ in 0..500 {
            twiins.keep_links(&mut watch).unwrap();
        }
        let tries = system.link_changes.borrow().len();
        assert!((2..=20).contains(&tries), "{tries}");
        assert_eq!(twiins.health().unwrap(), vec![UserError::new("health_links_taken")]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn two_accounts_never_end_up_on_the_same_settings_folder() {
        let root = temp_root("shared-settings");
        let home = root.join("home");
        let system = FakeSystem { home: Some(home.clone()), ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());
        let lumen = twiins.set_up(&[new_account("Lumen")]).unwrap().remove(0);
        let folder = lumen.config_dir.clone().unwrap();
        twiins.remove_profile(&lumen.id).unwrap();
        let again = twiins.set_up(&[setup::NewAccount { settings_folder: Some(folder.clone()), ..new_account("Second") }]).unwrap().remove(0);

        assert_eq!(code_of(twiins.restore_removed(&lumen.id).unwrap_err()), "error_folder_in_use");
        assert_eq!(twiins.profiles().unwrap().len(), 1);
        let third = NewProfile { app: "claude", name: "Third", colour: "blue", existing_data_dir: None, existing_config_dir: Some(folder.clone()) };
        assert_eq!(code_of(twiins.add_profile(third).unwrap_err()), "error_folder_in_use");

        twiins.change(|file| { file.profiles.push(lumen.clone()); Ok(()) }).unwrap();
        assert_eq!(code_of(twiins.start_over(&lumen.id).unwrap_err()), "error_folder_in_use");
        assert!(folder.is_dir());
        assert_eq!(again.config_dir, Some(folder));
    }

    #[test]
    fn the_window_receives_every_field_of_a_planned_account() {
        let root = temp_root("setup-shape");
        let system = FakeSystem { home: Some(root.join("home")), ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());
        let planned = twiins.plan_setup(&[setup::NewAccount { original: true, ..new_account("Personal") }]).unwrap();

        let sent = serde_json::to_value(&planned[0]).unwrap();

        assert_eq!(sent["created_folders"], serde_json::json!([]));
        assert_eq!(sent["no_terminal_command"], serde_json::json!(false));
    }

    fn code_of(error: anyhow::Error) -> &'static str {
        error.downcast_ref::<UserError>().unwrap().code
    }

    fn new_account(name: &str) -> setup::NewAccount {
        setup::NewAccount { app: "claude".into(), name: name.into(), colour: "blue".into(), original: false, settings_folder: None, terminal_command: true }
    }

    #[test]
    fn the_planned_setup_is_what_is_made_and_planning_makes_nothing() {
        let root = temp_root("setup");
        let home = root.join("home");
        let system = FakeSystem { home: Some(home.clone()), ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());
        std::fs::create_dir_all(home.join(".claude-lumen/projects")).unwrap();
        std::fs::create_dir_all(home.join(".local/bin")).unwrap();
        std::fs::write(home.join(".local/bin/claude-garden"), "#!/bin/sh\necho mine\n").unwrap();
        let accounts = [
            setup::NewAccount { original: true, ..new_account("Personal") },
            setup::NewAccount { settings_folder: Some(home.join(".claude-lumen")), ..new_account("Lumen") },
            setup::NewAccount { terminal_command: false, ..new_account("Studio") },
            new_account("Studio"),
            new_account("Garden"),
        ];

        let plan = twiins.plan_setup(&accounts).unwrap();

        assert!(twiins.profiles().unwrap().is_empty() && !home.join(".claude-studio").exists());
        let data = |name: &str| home.join("Library/Application Support").join(name);
        assert_eq!((&plan[0].profile.data_dir, &plan[0].profile.config_dir), (&data("Claude"), &Some(home.join(".claude"))));
        assert_eq!((&plan[1].profile.data_dir, &plan[1].profile.config_dir), (&data("Claude-lumen"), &Some(home.join(".claude-lumen"))));
        assert_eq!(plan[1].profile.created_folders, [data("Claude-lumen")], "a folder the person already had is not Twiins'");
        assert_eq!(plan[3].profile.id, "studio-2");
        let taken: Vec<_> = plan.iter().map(|account| account.command.as_ref().unwrap().taken).collect();
        assert_eq!(taken, [false, false, false, false, true]);

        let made = twiins.set_up(&accounts).unwrap();

        assert_eq!(made, plan.into_iter().map(|account| account.profile).collect::<Vec<_>>());
        assert_eq!(twiins.profiles().unwrap().len(), 5);
        assert!(made.iter().skip(1).all(|profile| profile.data_dir.is_dir() && profile.config_dir.as_ref().unwrap().is_dir()));
        assert!(!home.join(".claude-lumen/CLAUDE.md").exists(), "nothing is written into a folder the person already had");
        let command = |name: &str| home.join(".local/bin").join(name).exists();
        assert!(command("claude-lumen") && !command("claude-studio") && command("claude-studio-2"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_setup_with_one_bad_account_sets_up_none() {
        let root = temp_root("setup-fails");
        let home = root.join("home");
        let system = FakeSystem { home: Some(home.clone()), ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());
        let original = |name| setup::NewAccount { original: true, ..new_account(name) };
        assert!(twiins.set_up(&[new_account("Studio"), original("Personal"), original("Again")]).is_err());
        assert!(twiins.profiles().unwrap().is_empty());
        assert!(!home.join(".claude-studio").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn two_accounts_of_one_setup_cannot_share_a_settings_folder() {
        let root = temp_root("setup-shared");
        let home = root.join("home");
        let system = FakeSystem { home: Some(home.clone()), ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());
        let on_lumen = |name| setup::NewAccount { settings_folder: Some(home.join(".claude-lumen")), ..new_account(name) };
        let failure = twiins.plan_setup(&[on_lumen("Lumen"), on_lumen("Work")]).unwrap_err();
        assert_eq!(failure.downcast_ref::<UserError>().unwrap().code, "error_folder_in_use");
        assert!(!root.exists());
    }

    #[test]
    fn the_terminal_command_can_be_taken_away_and_given_back() {
        let root = temp_root("command-choice");
        let home = root.join("home");
        let system = FakeSystem { home: Some(home.clone()), ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());
        twiins.add_profile(new_profile("Acme")).unwrap();
        let command = home.join(".local/bin/claude-acme");
        assert_eq!(twiins.profiles().unwrap()[0].command, Some(TerminalCommand { name: "claude-acme".into(), taken: false, usual: false }));
        twiins.set_terminal_command("acme", false).unwrap();
        assert!(!command.exists());
        twiins.set_terminal_command("acme", true).unwrap();
        assert!(command.exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_profile_whose_data_folder_is_gone_says_so() {
        let root = temp_root("folder-gone");
        let system = FakeSystem { home: Some(root.join("home")), ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());
        twiins.adopt("claude", "Work", "blue").unwrap();
        let profile = twiins.add_profile(new_profile("Acme")).unwrap();
        std::fs::remove_dir_all(&profile.data_dir).unwrap();
        let codes: Vec<Vec<&str>> = twiins.profiles().unwrap().iter().map(|status| status.warnings.iter().map(|w| w.code).collect()).collect();
        assert_eq!(codes, [vec![], vec!["warning_folder_missing"]]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn mixed_folders_are_fixed_by_going_back_to_the_usual_settings() {
        let root = temp_root("unmix-usual");
        let home = root.join("home");
        let system = FakeSystem { home: Some(home.clone()), ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());
        let mixed = add_mixed_profile(&twiins, &home);

        twiins.set_folders(&mixed.id, mixed.data_dir.clone(), Some(home.join(".claude"))).unwrap();

        let status = twiins.profiles().unwrap().remove(0);
        assert!(status.profile.adopted && status.warnings.is_empty(), "{status:?}");
        twiins.open(&mixed.id).unwrap();
        assert!(system.launches.borrow()[0].0.is_empty(), "it opens like the original app");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn mixed_folders_are_fixed_by_a_data_folder_of_its_own() {
        let root = temp_root("unmix-own");
        let home = root.join("home");
        let system = FakeSystem { home: Some(home.clone()), ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());
        let mixed = add_mixed_profile(&twiins, &home);
        let usual = mixed.data_dir.clone();
        std::fs::create_dir_all(&usual).unwrap();

        twiins.give_own_data_folder(&mixed.id).unwrap();

        let status = twiins.profiles().unwrap().remove(0);
        assert_eq!(status.profile.config_dir, mixed.config_dir);
        assert!(status.profile.data_dir != usual && status.profile.data_dir.is_dir() && usual.is_dir());
        assert_eq!(status.profile.created_folders, [status.profile.data_dir.clone()]);
        assert!(status.warnings.is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_folder_another_profile_took_over_is_never_offered_for_the_trash() {
        let root = temp_root("space-shared");
        let home = root.join("home");
        let system = FakeSystem { home: Some(home.clone()), ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());
        let old = twiins.add_profile(new_profile("Studio")).unwrap();
        std::fs::write(old.data_dir.join("file"), "12345").unwrap();
        twiins.remove_profile("studio").unwrap();
        let settings = old.config_dir.clone().unwrap();
        twiins.add_profile(NewProfile { existing_config_dir: Some(settings.clone()), ..new_profile("Garden") }).unwrap();

        assert_eq!(twiins.space().unwrap()[0].bytes, 5);
        twiins.free_space("studio").unwrap();

        assert_eq!(*system.trashed.borrow(), [old.data_dir]);
        assert!(settings.is_dir());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn usage_counts_both_folders_and_the_sessions() {
        let root = temp_root("usage");
        let home = root.join("home");
        let system = FakeSystem { home: Some(home.clone()), ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());
        twiins.adopt("claude", "Work", "blue").unwrap();
        let data = home.join("Library/Application Support/Claude");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("file"), "12345").unwrap();
        std::fs::create_dir_all(home.join(".claude/projects/-work")).unwrap();
        std::fs::write(home.join(".claude/projects/-work/one.jsonl"), "123").unwrap();
        assert_eq!(twiins.usage("work").unwrap(), Usage { data_bytes: 5, settings_bytes: Some(3), sessions: 1 });
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn sign_in_links_tell_waiting_from_taken() {
        let root = temp_root("links-state");
        let system = FakeSystem { links_always_lost: true, ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());
        let mut watch = LinkWatch::default();
        twiins.adopt("claude", "Work", "blue").unwrap();
        assert_eq!(twiins.links_state(&watch).unwrap(), LinksState::OneAccount);
        twiins.add_profile(new_profile("Personal")).unwrap();
        assert_eq!(twiins.links_state(&watch).unwrap(), LinksState::Recovering);
        for _ in 0..20 {
            twiins.keep_links(&mut watch).unwrap();
        }
        assert_eq!(twiins.links_state(&watch).unwrap(), LinksState::Taken);

        let tries = system.link_changes.borrow().len();
        twiins.recover_links(&mut watch).unwrap();
        assert_eq!(system.link_changes.borrow().len(), tries + 1);
        assert_eq!(twiins.links_state(&watch).unwrap(), LinksState::Recovering);
        system.links_held.set(true);
        assert_eq!(twiins.links_state(&watch).unwrap(), LinksState::Active);

        twiins.set_link_routing(false).unwrap();
        assert_eq!(twiins.links_state(&watch).unwrap(), LinksState::Off);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn freeing_space_does_not_count_sessions_in_a_folder_that_stays() {
        let root = temp_root("space-kept");
        let home = root.join("home");
        let system = FakeSystem { home: Some(home.clone()), ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());
        let lumen = home.join(".claude-lumen");
        std::fs::create_dir_all(lumen.join("projects/-work")).unwrap();
        std::fs::write(lumen.join("projects/-work/one.jsonl"), "{}").unwrap();
        twiins.add_profile(NewProfile { existing_config_dir: Some(lumen.clone()), ..new_profile("Lumen") }).unwrap();
        twiins.remove_profile("lumen").unwrap();
        let left = twiins.space().unwrap().remove(0);
        assert_eq!((left.sessions, left.kept_folder), (0, Some(lumen)));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_original_app_cannot_be_kept_twice_under_another_profile() {
        let root = temp_root("original-twice");
        let home = root.join("home");
        let system = FakeSystem { home: Some(home.clone()), ..Default::default() };
        let twiins = Twiins::with_root(&system, root.clone());
        add_mixed_profile(&twiins, &home);
        let failure = twiins.adopt("claude", "Personal", "blue").unwrap_err();
        assert_eq!(failure.downcast_ref::<UserError>().unwrap().code, "error_folder_in_use");
        assert!(twiins.discover("claude").unwrap().original.is_some());
        std::fs::remove_dir_all(root).unwrap();
    }
}
