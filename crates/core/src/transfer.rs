//! Copies the sessions an account left in the app's usual folders into the account's own profile. The usual folders are only read.
use crate::account_folder;
use crate::app_state;
use crate::conversation::{self, Comparison};
use crate::discovery::Session;
use crate::error::UserError;
use crate::matching::running_pid;
use crate::profile::Profile;
use crate::recipe::Recipe;
use crate::system::System;
use crate::{app_copy, position, Twiins};
use anyhow::{Context, Result};
use serde::Serialize;
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Blocked {
    NotSignedIn,
    /// The app's usual window is on this same account, so its sessions are already where they belong.
    SameAccountAsOriginal,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SessionCopy {
    pub blocked: Option<Blocked>,
    pub ready: Vec<ReadySession>,
    pub already_there: usize,
    /// Listed, but with no conversation the profile can open.
    pub without_conversation: usize,
    /// Of the ready ones, those whose copy in the usual folder has messages the profile's copy lacks. The profile's copy stays.
    pub more_in_original: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReadySession {
    /// Its record, as a path inside the data folder.
    pub record: PathBuf,
    pub title: String,
    pub last_used: Option<u64>,
    /// Absent when the profile's settings folder already holds it.
    #[serde(skip)]
    conversation: Option<PathBuf>,
    #[serde(skip)]
    id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CopiedSessions {
    pub sessions: usize,
    pub conversations: usize,
    /// Copied, but reading them back did not give what was expected.
    pub unconfirmed: usize,
    /// Files the profile already had with other content. They stay as they were.
    pub kept: Vec<PathBuf>,
    pub backup: PathBuf,
}

struct Folders {
    usual_data: PathBuf,
    usual_settings: PathBuf,
    records: String,
    key: String,
    conversations: String,
    notes: Option<String>,
    index: Option<String>,
    history: Option<String>,
    memory: Option<String>,
}

impl Folders {
    fn of<S: System>(twiins: &Twiins<S>, recipe: &Recipe) -> Option<Self> {
        Some(Folders {
            usual_data: twiins.default_data_dir(recipe)?,
            usual_settings: twiins.default_config_dir(recipe)?,
            records: recipe.account_folder.session_records.clone()?,
            key: recipe.account_folder.session_record_key.clone()?,
            conversations: recipe.account_folder.sessions_folder.clone()?,
            notes: recipe.account_folder.session_notes.clone(),
            index: recipe.account_folder.session_index.clone(),
            history: recipe.account_folder.file_history.clone(),
            memory: recipe.account_folder.project_memory.clone(),
        })
    }
}

impl<S: System> Twiins<S> {
    /// What can be copied into the profile. Nothing is written.
    pub fn sessions_to_copy(&self, id: &str) -> Result<SessionCopy> {
        let profile = self.profile(id)?;
        let Some(account) = app_state::read(&profile.data_dir).account else {
            return Ok(SessionCopy { blocked: Some(Blocked::NotSignedIn), ..Default::default() });
        };
        let recipe = self.recipe(&profile.app)?;
        let Some(folders) = Folders::of(self, &recipe) else { return Ok(SessionCopy::default()) };
        if profile.data_dir == folders.usual_data || app_state::read(&folders.usual_data).account.as_ref() == Some(&account) {
            return Ok(SessionCopy { blocked: Some(Blocked::SameAccountAsOriginal), ..Default::default() });
        }
        let found = self.discover(&profile.app)?.accounts.into_iter().find(|found| found.id == account);
        plan(&profile, &folders, found.map(|found| found.sessions).unwrap_or_default(), &account)
    }

    /// The windows that must be closed before copying: the app's usual one and the profile's.
    pub fn open_windows_for_copy(&self, id: &str) -> Result<OpenWindows> {
        let profile = self.profile(id)?;
        let recipe = self.recipe(&profile.app)?;
        let processes = self.system.processes();
        let usual = self.default_data_dir(&recipe).zip(self.installed(&recipe));
        let original = usual.is_some_and(|(data_dir, app)| {
            let original = Profile { data_dir: data_dir.clone(), adopted: true, ..profile.clone() };
            running_pid(&original, &recipe, &[app.executable], &processes, Some(&data_dir)).is_some()
        });
        let own = self.pid_of(&profile).or_else(|| self.astray_pid_of(&profile, &processes)).is_some() || app_copy::in_use(&self.root, id, &processes);
        Ok(OpenWindows { original, profile: own })
    }

    /// Copies the chosen records, and the conversations the profile lacks. Safe to run again after being cut short.
    pub fn copy_sessions(&self, id: &str, chosen: &[PathBuf]) -> Result<CopiedSessions> {
        let _one_at_a_time = self.lock(COPYING_LOCK)?;
        let profile = self.profile(id)?;
        let open = self.open_windows_for_copy(id)?;
        if open.original || open.profile {
            let name = if open.original { self.recipe(&profile.app)?.name } else { profile.name.clone() };
            return Err(UserError::new("error_close_first").with("name", name).into());
        }
        let plan = self.sessions_to_copy(id)?;
        if plan.blocked.is_some() {
            return Err(UserError::new("error_sessions_other_account").with("name", &profile.name).into());
        }
        let ready: Vec<ReadySession> = plan.ready.into_iter().filter(|session| chosen.contains(&session.record)).collect();
        let recipe = self.recipe(&profile.app)?;
        let folders = Folders::of(self, &recipe).expect("a plan needs these folders");
        let backup = self.back_up_before_copying(&profile, &folders, ready.iter().any(|session| session.conversation.is_some()))?;
        let mut copied = CopiedSessions { sessions: 0, conversations: 0, unconfirmed: 0, kept: vec![], backup };
        let mut kept = BTreeSet::new();
        for session in &ready {
            if copy_session(session, &profile, &folders, &mut kept)? {
                copied.sessions += 1;
                copied.conversations += usize::from(session.conversation.is_some());
            } else {
                copied.unconfirmed += 1;
            }
        }
        copied.kept = kept.into_iter().collect();
        Ok(copied)
    }

    fn profile(&self, id: &str) -> Result<Profile> {
        let mut file = self.load()?;
        let index = position(&file.profiles, id)?;
        Ok(file.profiles.swap_remove(index))
    }

    fn back_up_before_copying(&self, profile: &Profile, folders: &Folders, with_conversations: bool) -> Result<PathBuf> {
        let backups = self.root.join("backups");
        let names = std::iter::once(format!("{}-{}", profile.id, crate::now())).chain((2..).map(|copy| format!("{}-{}-{copy}", profile.id, crate::now())));
        let backup = names.map(|name| backups.join(name)).find(|folder| !folder.exists()).expect("an unused folder name");
        std::fs::create_dir_all(&backup).with_context(|| format!("creating {}", backup.display()))?;
        let mut kept = vec![profile.data_dir.join(&folders.records)];
        kept.extend(folders.notes.iter().map(|notes| profile.data_dir.join(notes)));
        if let Some(settings) = &profile.config_dir {
            kept.extend(folders.history.iter().map(|history| settings.join(history)));
            kept.extend(with_conversations.then(|| settings.join(&folders.conversations)));
        }
        for folder in kept.iter().filter(|folder| folder.is_dir()) {
            self.system.copy_folder(folder, &backup.join(folder.file_name().expect("a named folder")))?;
        }
        Ok(backup)
    }
}

const COPYING_LOCK: &str = "sessions.lock";

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct OpenWindows {
    pub original: bool,
    pub profile: bool,
}

fn plan(profile: &Profile, folders: &Folders, sessions: Vec<Session>, account: &str) -> Result<SessionCopy> {
    let listed = crate::listed_sessions(&profile.data_dir.join(&folders.records), Some(account), &folders.key);
    let mut plan = SessionCopy::default();
    let mut seen = HashSet::new();
    for session in sessions {
        let record = session.record.strip_prefix(&folders.usual_data).context("a record outside the usual folder")?.to_path_buf();
        let Some(conversation) = session.conversation.filter(|_| !session.files.is_empty()) else {
            plan.without_conversation += 1;
            continue;
        };
        if profile.data_dir.join(&record).exists() || listed.contains(&conversation) || !seen.insert(conversation.clone()) {
            plan.already_there += 1;
            continue;
        }
        let held_by = |settings: &Path| session.files.iter().find(|file| file.starts_with(settings));
        let own = profile.config_dir.as_deref().and_then(held_by);
        let usual = held_by(&folders.usual_settings);
        if own.is_none() && profile.config_dir.as_ref() == Some(&folders.usual_settings) {
            plan.without_conversation += 1;
            continue;
        }
        if let (Some(own), Some(usual)) = (own, usual.filter(|usual| Some(*usual) != own)) {
            plan.more_in_original += usize::from(has_more(usual, own)?);
        }
        let missing = if own.is_some() { None } else { usual.or(session.files.first()).cloned() };
        plan.ready.push(ReadySession { record, title: session.title, last_used: session.last_used, conversation: missing, id: conversation });
    }
    Ok(plan)
}

fn has_more(usual: &Path, own: &Path) -> Result<bool> {
    Ok(matches!(conversation::compare(usual, own)?, Comparison::FirstIsComplete | Comparison::EachHasItsOwn))
}

/// The record goes last: while it is missing, the session counts as not copied yet. Returns whether the copies read back as expected.
fn copy_session(session: &ReadySession, profile: &Profile, folders: &Folders, kept: &mut BTreeSet<PathBuf>) -> Result<bool> {
    let mut whole = true;
    if let Some(settings) = &profile.config_dir {
        let mut from_settings = folders.usual_settings.as_path();
        if let Some(conversation) = &session.conversation {
            let project = conversation.parent().context("a conversation outside any project")?;
            from_settings = project.ancestors().nth(2).context("a project outside any settings folder")?;
            let own_project = settings.join(project.strip_prefix(from_settings)?);
            let files = [Some(session.id.as_str()), folders.memory.as_deref()].into_iter().flatten();
            for folder in files {
                whole &= copy_checked(&project.join(folder), &own_project.join(folder), kept)?;
            }
            let name = conversation.file_name().context("a conversation without a name")?;
            whole &= copy_checked(conversation, &own_project.join(name), kept)?;
        }
        if let Some(history) = &folders.history {
            let history = Path::new(history).join(&session.id);
            whole &= copy_checked(&from_settings.join(&history), &settings.join(&history), kept)?;
        }
    }
    let source = folders.usual_data.join(&session.record);
    let mut text = std::fs::read_to_string(&source).with_context(|| format!("reading {}", source.display()))?;
    if let Some(notes) = &folders.notes {
        text = move_notes(&text, &folders.usual_data.join(notes), &profile.data_dir.join(notes))?;
    }
    let record = profile.data_dir.join(&session.record);
    if let Some(index) = &folders.index {
        let original = source.with_file_name(index);
        if original.is_file() {
            account_folder::copy_missing(&original, &record.with_file_name(index))?;
        }
    }
    account_folder::write_missing(&record, text.as_bytes())?;
    Ok(whole && std::fs::read(&record)? == text.as_bytes())
}

/// Copies what `to` lacks and reads it back. Files `to` had with other content stay and go into `kept`.
fn copy_checked(from: &Path, to: &Path, kept: &mut BTreeSet<PathBuf>) -> Result<bool> {
    if from.is_dir() {
        let mut whole = true;
        for entry in std::fs::read_dir(from).with_context(|| format!("reading {}", from.display()))? {
            let entry = entry?;
            whole &= copy_checked(&entry.path(), &to.join(entry.file_name()), kept)?;
        }
        return Ok(whole);
    }
    if !from.exists() {
        return Ok(true);
    }
    let was_there = to.exists();
    account_folder::copy_missing(from, to)?;
    let same = to.is_file() && std::fs::read(from)? == std::fs::read(to)?;
    if was_there && !same {
        kept.insert(to.to_path_buf());
    }
    Ok(was_there || same)
}

/// Copies the notes a record points to and points it at the copies. The rest of the text stays byte for byte.
fn move_notes(text: &str, from: &Path, to: &Path) -> Result<String> {
    let quoted = |path: &Path| Ok::<_, anyhow::Error>(serde_json::to_string(&format!("{}/", path.display()))?.trim_end_matches('"').to_string());
    let (old, new) = (quoted(from)?, quoted(to)?);
    for (start, _) in text.match_indices(&old) {
        let name = text[start + old.len()..].split(['"', '/', '\\']).next().unwrap_or("");
        let notes = from.join(name);
        if !name.is_empty() && name != ".." && notes.is_dir() {
            account_folder::copy_missing(&notes, &to.join(name))?;
        }
    }
    Ok(text.replace(&old, &new))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_copy::AppCopy;
    use crate::system::{InstalledApp, KeychainPrompt, Process};
    use crate::NewProfile;
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const USUAL: &str = "Library/Application Support/Claude";
    const LUMEN: &str = "Library/Application Support/Claude-lumen";
    const CLAUDE: &str = "/Applications/Claude.app/Contents/MacOS/Claude";

    struct Mac {
        home: PathBuf,
        processes: RefCell<Vec<Process>>,
    }

    impl Mac {
        /// Lumen's sessions are listed in the usual folder, which is now on another account. Lumen has its own profile.
        fn new() -> Self {
            static MADE: AtomicUsize = AtomicUsize::new(0);
            let home = std::env::temp_dir().join(format!("twiins-transfer-{}-{}", std::process::id(), MADE.fetch_add(1, Ordering::Relaxed)));
            std::fs::create_dir_all(&home).unwrap();
            let mac = Mac { home: home.canonicalize().unwrap(), processes: RefCell::default() };
            mac.sign_in(USUAL, "personal");
            mac.write(".claude-lumen/projects/-work/seed.jsonl", "{}");
            let existing = Some(mac.home.join(".claude-lumen"));
            mac.twiins().add_profile(NewProfile { app: "claude", name: "Lumen", colour: "blue", existing_data_dir: None, existing_config_dir: existing }).unwrap();
            mac.sign_in(LUMEN, "lumen");
            mac
        }

        fn twiins(&self) -> Twiins<&Mac> {
            Twiins::with_root(self, self.home.join("Twiins"))
        }

        fn write(&self, path: &str, text: &str) -> PathBuf {
            let path = self.home.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            path
        }

        fn read(&self, path: &str) -> String {
            std::fs::read_to_string(self.home.join(path)).unwrap()
        }

        fn sign_in(&self, data_dir: &str, account: &str) {
            self.write(&format!("{data_dir}/config.json"), &format!(r#"{{"lastKnownAccountUuid":"{account}"}}"#));
        }

        fn list(&self, account: &str, name: &str, conversation: &str) {
            self.write(&format!("{USUAL}/claude-code-sessions/{account}/org/{name}.json"), &format!(r#"{{"cliSessionId":"{conversation}","title":"{name}"}}"#));
        }

        fn plan(&self) -> SessionCopy {
            self.twiins().sessions_to_copy("lumen").unwrap()
        }

        fn copy_all(&self) -> Result<CopiedSessions> {
            let chosen: Vec<PathBuf> = self.plan().ready.into_iter().map(|session| session.record).collect();
            self.twiins().copy_sessions("lumen", &chosen)
        }

        fn everything_under(&self, path: &str) -> BTreeMap<PathBuf, Vec<u8>> {
            fn collect(folder: &Path, found: &mut BTreeMap<PathBuf, Vec<u8>>) {
                for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                    match entry.path() {
                        path if path.is_dir() => collect(&path, found),
                        path => drop(found.insert(path.clone(), std::fs::read(path).unwrap())),
                    }
                }
            }
            let mut found = BTreeMap::new();
            collect(&self.home.join(path), &mut found);
            found
        }
    }

    impl Drop for Mac {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.home);
        }
    }

    impl System for &Mac {
        fn home(&self) -> PathBuf {
            self.home.clone()
        }
        fn preferred_language(&self) -> String {
            "en".into()
        }
        fn installed_apps(&self) -> Vec<InstalledApp> {
            vec![InstalledApp {
                bundle_id: "com.anthropic.claudefordesktop".into(),
                name: "Claude".into(),
                path: "/Applications/Claude.app".into(),
                executable: CLAUDE.into(),
                version: None,
                electron: true,
            }]
        }
        fn processes(&self) -> Vec<Process> {
            self.processes.borrow().iter().map(|p| Process { pid: p.pid, command: p.command.clone() }).collect()
        }
        fn window_order(&self) -> Vec<i32> {
            vec![]
        }
        fn launch(&self, _: &InstalledApp, _: &[String], _: &BTreeMap<String, String>) -> Result<()> {
            unreachable!()
        }
        fn bring_to_front(&self, _: i32) -> Result<()> {
            unreachable!()
        }
        fn quit(&self, _: i32) {
            unreachable!()
        }
        fn copy_folder(&self, from: &Path, to: &Path) -> Result<()> {
            account_folder::copy_missing(from, to)
        }
        fn make_copy(&self, _: &InstalledApp, _: &AppCopy, _: &Path) -> Result<()> {
            unreachable!()
        }
        fn links_come_to_twiins(&self) -> Result<bool> {
            unreachable!()
        }
        fn route_links(&self, _: bool) -> Result<()> {
            unreachable!()
        }
        fn register_app(&self, _: &Path) {
            unreachable!()
        }
        fn share_keychain_items(&self, _: &str, _: &InstalledApp, _: &KeychainPrompt) -> Result<()> {
            unreachable!()
        }
        fn trash(&self, _: &Path) -> Result<()> {
            unreachable!()
        }
    }

    #[test]
    fn lists_the_accounts_sessions_in_its_profile_and_leaves_the_original_as_it_was() {
        let mac = Mac::new();
        mac.list("lumen", "local_a", "one");
        mac.list("personal", "local_p", "theirs");
        mac.write(".claude-lumen/projects/-work/one.jsonl", "{\"uuid\":\"1\"}\n");
        mac.write(".claude/projects/-work/theirs.jsonl", "{\"uuid\":\"2\"}\n");
        let originals = || (mac.everything_under("Library/Application Support/Claude"), mac.everything_under(".claude"));
        let (before, kept) = (originals(), mac.everything_under(".claude-lumen"));

        let copied = mac.copy_all().unwrap();

        assert_eq!((copied.sessions, copied.conversations), (1, 0));
        assert_eq!(mac.read(&format!("{LUMEN}/claude-code-sessions/lumen/org/local_a.json")), mac.read(&format!("{USUAL}/claude-code-sessions/lumen/org/local_a.json")));
        assert!(!mac.home.join(LUMEN).join("claude-code-sessions/personal").exists());
        assert_eq!(originals(), before);
        assert_eq!(mac.everything_under(".claude-lumen"), kept, "the conversation was already there");
    }

    #[test]
    fn a_conversation_the_profile_lacks_comes_whole_with_its_companion_folder() {
        let mac = Mac::new();
        mac.list("lumen", "local_a", "one");
        let text = "{\"type\":\"summary\"}\n{\"uuid\":\"1\"}\nnot json\n";
        mac.write(".claude/projects/-work/one.jsonl", text);
        mac.write(".claude/projects/-work/one/agent.jsonl", "helper");

        assert_eq!(mac.copy_all().unwrap().conversations, 1);

        assert_eq!(mac.read(".claude-lumen/projects/-work/one.jsonl"), text);
        assert_eq!(mac.read(".claude-lumen/projects/-work/one/agent.jsonl"), "helper");
    }

    #[test]
    fn nothing_is_copied_until_the_profile_signs_in_to_an_account() {
        let mac = Mac::new();
        mac.list("lumen", "local_a", "one");
        mac.write(".claude-lumen/projects/-work/one.jsonl", "{}");
        let record = PathBuf::from("claude-code-sessions/lumen/org/local_a.json");
        let copy = || mac.twiins().copy_sessions("lumen", std::slice::from_ref(&record));

        std::fs::remove_file(mac.home.join(LUMEN).join("config.json")).unwrap();
        assert_eq!(mac.plan().blocked, Some(Blocked::NotSignedIn));
        assert!(copy().is_err());

        mac.sign_in(LUMEN, "personal");
        assert_eq!(mac.plan().blocked, Some(Blocked::SameAccountAsOriginal));
        assert!(copy().is_err());

        mac.sign_in(LUMEN, "someone-else");
        assert_eq!(copy().unwrap().sessions, 0, "another account's sessions are never offered");
        assert!(!mac.home.join(LUMEN).join("claude-code-sessions").exists());
    }

    #[test]
    fn both_windows_must_be_closed() {
        let mac = Mac::new();
        mac.list("lumen", "local_a", "one");
        mac.write(".claude-lumen/projects/-work/one.jsonl", "{}");
        let own = format!("{CLAUDE} --user-data-dir={}", mac.home.join(LUMEN).display());
        let copy_of_the_app = format!("{}/Claude Lumen.app/Contents/Frameworks/Helper", mac.home.join("Twiins/apps/lumen").display());
        for command in [CLAUDE.to_string(), own, copy_of_the_app] {
            mac.processes.replace(vec![Process { pid: 7, command: command.clone() }]);
            assert!(mac.copy_all().is_err(), "{command}");
        }
        assert!(!mac.home.join(LUMEN).join("claude-code-sessions").exists());
        mac.processes.replace(vec![]);
        assert_eq!(mac.copy_all().unwrap().sessions, 1);
    }

    #[test]
    fn says_what_is_left_out_and_never_replaces_what_the_profile_has() {
        let mac = Mac::new();
        for (record, conversation) in [("local_new", "new"), ("local_there", "there"), ("local_renamed", "renamed"), ("local_gone", "gone")] {
            mac.list("lumen", record, conversation);
        }
        for conversation in ["new", "there", "renamed"] {
            mac.write(&format!(".claude-lumen/projects/-work/{conversation}.jsonl"), "{\"uuid\":\"1\"}\n");
        }
        mac.write(".claude/projects/-work/new.jsonl", "{\"uuid\":\"1\"}\n{\"uuid\":\"2\"}\n");
        mac.write(&format!("{LUMEN}/claude-code-sessions/lumen/org/local_there.json"), "mine");
        mac.write(&format!("{LUMEN}/claude-code-sessions/lumen/org/local_other.json"), r#"{"cliSessionId":"renamed"}"#);

        let plan = mac.plan();
        assert_eq!(plan.ready.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["local_new"]);
        assert_eq!((plan.already_there, plan.without_conversation, plan.more_in_original), (2, 1, 1));

        let copied = mac.copy_all().unwrap();
        assert_eq!(mac.read(&format!("{LUMEN}/claude-code-sessions/lumen/org/local_there.json")), "mine");
        assert_eq!(mac.read(".claude-lumen/projects/-work/new.jsonl"), "{\"uuid\":\"1\"}\n");
        assert_eq!(std::fs::read_to_string(copied.backup.join("claude-code-sessions/lumen/org/local_there.json")).unwrap(), "mine");
        assert_eq!(mac.copy_all().unwrap().sessions, 0, "running it again has nothing left to do");
    }

    #[test]
    fn an_account_that_already_has_its_sessions_is_offered_none() {
        let mac = Mac::new();
        for number in 0..40 {
            let name = format!("local_{number}");
            mac.list("lumen", &name, &format!("conversation-{number}"));
            mac.write(&format!(".claude-lumen/projects/-work/conversation-{number}.jsonl"), "{\"uuid\":\"1\"}\n");
            mac.write(
                &format!("{LUMEN}/claude-code-sessions/lumen/org/{name}.json"),
                &format!(r#"{{"cliSessionId":"conversation-{number}","title":"renamed since","isArchived":true}}"#),
            );
        }
        let before = mac.everything_under(LUMEN);

        let plan = mac.plan();
        assert_eq!((plan.blocked, plan.ready.len(), plan.already_there), (None, 0, 40));
        let everything: Vec<PathBuf> = (0..40).map(|number| format!("claude-code-sessions/lumen/org/local_{number}.json").into()).collect();
        assert_eq!(mac.twiins().copy_sessions("lumen", &everything).unwrap().sessions, 0);
        assert_eq!(mac.everything_under(LUMEN), before);
    }

    #[test]
    fn the_archived_index_comes_along_unless_the_profile_has_one() {
        let mac = Mac::new();
        for org in ["org", "other"] {
            mac.write(&format!("{USUAL}/claude-code-sessions/lumen/{org}/local_{org}.json"), &format!(r#"{{"cliSessionId":"{org}"}}"#));
            mac.write(&format!("{USUAL}/claude-code-sessions/lumen/{org}/archived-sessions.idx"), "original");
            mac.write(&format!(".claude-lumen/projects/-work/{org}.jsonl"), "{}");
        }
        mac.write(&format!("{USUAL}/claude-code-sessions/lumen/org/scheduled-tasks.json"), "[]");
        mac.write(&format!("{USUAL}/claude-code-sessions/lumen/org/deleted_local_gone.json"), r#"{"cliSessionId":"gone"}"#);
        mac.write(".claude-lumen/projects/-work/gone.jsonl", "{}");
        mac.write(&format!("{LUMEN}/claude-code-sessions/lumen/other/archived-sessions.idx"), "mine");

        let copied = mac.copy_all().unwrap();

        assert_eq!((copied.sessions, copied.unconfirmed), (2, 0));
        assert_eq!(mac.read(&format!("{LUMEN}/claude-code-sessions/lumen/org/archived-sessions.idx")), "original");
        assert_eq!(mac.read(&format!("{LUMEN}/claude-code-sessions/lumen/other/archived-sessions.idx")), "mine");
        assert!(!mac.home.join(LUMEN).join("claude-code-sessions/lumen/org/scheduled-tasks.json").exists());
    }

    #[test]
    fn file_history_comes_for_every_chosen_session_even_when_its_conversation_was_there() {
        let mac = Mac::new();
        for name in ["there", "lacking", "unchosen"] {
            mac.list("lumen", &format!("local_{name}"), name);
            mac.write(&format!(".claude/file-history/{name}/a@v1"), name);
        }
        mac.write(".claude-lumen/projects/-work/there.jsonl", "{}");
        mac.write(".claude-lumen/projects/-work/unchosen.jsonl", "{}");
        mac.write(".claude/projects/-work/lacking.jsonl", "{}");
        mac.write(".claude/file-history/there/b@v1", "original");
        let mine = mac.write(".claude-lumen/file-history/there/b@v1", "mine");
        let original = mac.everything_under(".claude");

        let chosen = ["there", "lacking"].map(|name| PathBuf::from(format!("claude-code-sessions/lumen/org/local_{name}.json")));
        let copied = mac.twiins().copy_sessions("lumen", &chosen).unwrap();

        assert_eq!((copied.sessions, copied.unconfirmed), (2, 0));
        assert_eq!(mac.read(".claude-lumen/file-history/there/a@v1"), "there");
        assert_eq!(mac.read(".claude-lumen/file-history/lacking/a@v1"), "lacking");
        assert!(!mac.home.join(".claude-lumen/file-history/unchosen").exists());
        assert_eq!(mac.read(".claude-lumen/file-history/there/b@v1"), "mine");
        assert_eq!(copied.kept, [mine]);
        assert_eq!(std::fs::read_to_string(copied.backup.join("file-history/there/b@v1")).unwrap(), "mine");
        assert_eq!(mac.everything_under(".claude"), original);
    }

    #[test]
    fn project_memory_comes_only_with_a_conversation_and_keeps_what_the_profile_wrote() {
        let mac = Mac::new();
        for (project, conversation) in [("-work", "lacking"), ("-home", "there")] {
            mac.list("lumen", &format!("local_{conversation}"), conversation);
            mac.write(&format!(".claude/projects/{project}/{conversation}.jsonl"), "{}");
            mac.write(&format!(".claude/projects/{project}/memory/new.md"), "new");
        }
        mac.write(".claude-lumen/projects/-home/there.jsonl", "{}");
        mac.write(".claude/projects/-work/memory/MEMORY.md", "original");
        mac.write(".claude/projects/-work/memory/same.md", "same");
        let mine = mac.write(".claude-lumen/projects/-work/memory/MEMORY.md", "mine");
        mac.write(".claude-lumen/projects/-work/memory/same.md", "same");
        let original = mac.everything_under(".claude");

        let copied = mac.copy_all().unwrap();

        assert_eq!((copied.sessions, copied.conversations, copied.unconfirmed), (2, 1, 0));
        assert_eq!(mac.read(".claude-lumen/projects/-work/memory/new.md"), "new");
        assert_eq!(mac.read(".claude-lumen/projects/-work/memory/MEMORY.md"), "mine");
        assert_eq!(copied.kept, [mine]);
        assert!(!mac.home.join(".claude-lumen/projects/-home/memory").exists());
        assert_eq!(std::fs::read_to_string(copied.backup.join("projects/-work/memory/MEMORY.md")).unwrap(), "mine");
        assert_eq!(mac.everything_under(".claude"), original);
    }

    #[test]
    fn only_the_chosen_sessions_are_copied() {
        let mac = Mac::new();
        for name in ["a", "b"] {
            mac.list("lumen", &format!("local_{name}"), name);
            mac.write(&format!(".claude-lumen/projects/-work/{name}.jsonl"), "{}");
        }
        let chosen = [PathBuf::from("claude-code-sessions/lumen/org/local_b.json"), PathBuf::from("../../escape.json")];
        assert_eq!(mac.twiins().copy_sessions("lumen", &chosen).unwrap().sessions, 1);
        assert_eq!(mac.plan().ready.len(), 1);
    }

    #[test]
    fn shared_notes_come_along_and_the_record_points_to_the_copy() {
        let mac = Mac::new();
        mac.write(".claude-lumen/projects/-work/one.jsonl", "{}");
        mac.write(&format!("{USUAL}/side-session-notes/local_parent/plan.md"), "notes");
        let record = |data_dir: &str| format!(r#"{{"cliSessionId":"one","notes":"{}/side-session-notes/local_parent","big":12345678901234567890123}}"#, mac.home.join(data_dir).display());
        mac.write(&format!("{USUAL}/claude-code-sessions/lumen/org/local_a.json"), &record(USUAL));

        mac.copy_all().unwrap();

        assert_eq!(mac.read(&format!("{LUMEN}/claude-code-sessions/lumen/org/local_a.json")), record(LUMEN));
        assert_eq!(mac.read(&format!("{LUMEN}/side-session-notes/local_parent/plan.md")), "notes");
        assert_eq!(mac.read(&format!("{USUAL}/side-session-notes/local_parent/plan.md")), "notes");
    }

    #[test]
    fn a_window_on_the_usual_settings_can_become_the_original() {
        let mac = Mac::new();
        let twiins = mac.twiins();
        let usual = mac.home.join(".claude");
        std::fs::create_dir_all(&usual).unwrap();
        let made = twiins.add_profile(NewProfile { app: "claude", name: "Personal", colour: "red", existing_data_dir: None, existing_config_dir: Some(usual.clone()) }).unwrap();
        let old = mac.write("Library/Application Support/Claude-personal/kept.txt", "kept");
        mac.write("Twiins/apps/personal/Claude Personal.app/x", "");
        let codes = || mac.twiins().profiles().unwrap().into_iter().find(|p| p.profile.id == made.id).unwrap().warnings.iter().map(|w| w.code).collect::<Vec<_>>();
        assert_eq!(codes(), ["warning_beside_original"]);

        mac.processes.replace(vec![Process { pid: 7, command: format!("{CLAUDE} --user-data-dir={}", made.data_dir.display()) }]);
        assert!(twiins.use_original(&made.id).is_err(), "its window is open");
        mac.processes.replace(vec![]);
        twiins.use_original(&made.id).unwrap();

        let now = twiins.profile(&made.id).unwrap();
        assert_eq!((now.adopted, now.data_dir, now.config_dir), (true, mac.home.join(USUAL), Some(usual)));
        assert!(codes().is_empty());
        assert!(old.exists());
        assert!(!mac.home.join("Twiins/apps/personal").exists());
    }
}
