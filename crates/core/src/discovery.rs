//! Finds the sign-ins, sessions and settings folders already on this Mac. It only reads.
use crate::account::Account;
use crate::system::System;
use crate::{app_state, Twiins};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Files a session's helpers write beside it.
const HELPER_PREFIX: &str = "agent-";
/// The app keeps deleted sessions and its own settings beside the records.
const RECORD_PREFIX: &str = "local_";

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Discovery {
    pub sign_ins: Vec<SignIn>,
    /// The app's usual settings folder first, then the ones beside it.
    pub settings_folders: Vec<SettingsFolder>,
    /// Records of sessions Twiins could not understand.
    pub unreadable: Vec<PathBuf>,
    /// The account that works in the app's usual data folder.
    pub original: Option<String>,
}

/// A Claude account that is, or once was, signed in to the app's usual window. Not to be confused with an `Account`, an entry in Twiins' list.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SignIn {
    pub id: String,
    pub signed_in: bool,
    pub sessions: Vec<Session>,
    /// Seconds since 1970.
    pub last_used: Option<u64>,
    /// The entry in Twiins' list that already uses this sign-in.
    pub account: Option<String>,
    /// The folder beside the usual one that holds most of its conversations, when any does.
    pub settings_folder: Option<PathBuf>,
}

/// One entry in the list of sessions the app shows for a sign-in.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Session {
    pub record: PathBuf,
    pub title: String,
    pub last_used: Option<u64>,
    /// Absent when the session was never started.
    pub conversation: Option<String>,
    /// Every copy of its conversation, in any settings folder.
    pub files: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SettingsFolder {
    pub path: PathBuf,
    /// `Studio` for `~/.claude-studio`. Absent for the usual folder.
    pub suggested_name: Option<String>,
    /// The account that runs on this folder.
    pub account: Option<String>,
    pub conversations: Vec<Conversation>,
    pub last_used: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Conversation {
    pub id: String,
    /// More than one when the same conversation was opened from several projects.
    pub files: Vec<PathBuf>,
    pub last_used: Option<u64>,
    /// Whether a sign-in's list shows it.
    pub listed: bool,
}

impl<S: System> Twiins<S> {
    pub fn discover(&self, app: &str) -> Result<Discovery> {
        let recipe = self.recipe(app)?;
        let notes = &recipe.account_folder;
        let known = self.load()?;
        let accounts: Vec<&Account> = known.accounts.iter().filter(|account| account.app == app).collect();
        let removed = known.removed.iter().filter(|account| account.app == app);
        let mut found = Discovery::default();
        if let (Some(usual), Some(conversations)) = (self.default_config_dir(&recipe), &notes.sessions_folder) {
            found.settings_folders = settings_folders(&usual, conversations, &accounts)?;
        }
        if let (Some(usual), Some(records)) = (self.default_data_dir(&recipe), &notes.session_records) {
            found.original = accounts.iter().find(|account| account.data_dir == usual).map(|account| account.id.clone());
            found.sign_ins = sign_ins(&usual, records, &found.settings_folders, &mut found.unreadable)?;
            let mut listed = conversations_of(&found.sign_ins);
            for sign_in in &mut found.sign_ins {
                let signed_in = accounts.iter().find(|p| app_state::read(&p.data_dir).sign_in.as_ref() == Some(&sign_in.id));
                let home = home_of(&sign_in.sessions, &found.settings_folders);
                let waiting_to_sign_in = || accounts.iter().find(|p| home.is_some_and(|f| f.account.as_ref() == Some(&p.id)) && app_state::read(&p.data_dir).sign_in.is_none());
                sign_in.account = signed_in.or_else(waiting_to_sign_in).map(|p| p.id.clone());
                sign_in.settings_folder = home.filter(|folder| folder.account.is_none()).map(|folder| folder.path.clone());
            }
            for account in accounts.iter().copied().chain(removed).filter(|account| account.data_dir != usual) {
                listed.extend(conversations_of(&sign_ins(&account.data_dir, records, &[], &mut found.unreadable)?));
            }
            for conversation in found.settings_folders.iter_mut().flat_map(|folder| &mut folder.conversations) {
                conversation.listed = listed.contains(&conversation.id);
            }
        }
        Ok(found)
    }
}

fn conversations_of(sign_ins: &[SignIn]) -> HashSet<String> {
    sign_ins.iter().flat_map(|sign_in| &sign_in.sessions).filter_map(|session| session.conversation.clone()).collect()
}

/// The fields Twiins reads from the app's record of a session.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(default)]
    title: String,
    last_activity_at: Option<u64>,
    cli_session_id: Option<String>,
}

fn sign_ins(data_dir: &Path, records: &str, folders: &[SettingsFolder], unreadable: &mut Vec<PathBuf>) -> Result<Vec<SignIn>> {
    let current = app_state::read(data_dir).sign_in;
    let mut ids: Vec<String> = folders_in(&data_dir.join(records))?.iter().filter_map(|folder| name_of(folder)).collect();
    ids.extend(current.clone().filter(|id| !ids.contains(id)));
    let mut sign_ins = ids
        .into_iter()
        .map(|id| {
            let sessions = sessions(&data_dir.join(records).join(&id), folders, unreadable)?;
            Ok(SignIn { signed_in: current.as_ref() == Some(&id), last_used: sessions.first().and_then(|s| s.last_used), id, account: None, settings_folder: None, sessions })
        })
        .collect::<Result<Vec<_>>>()?;
    sign_ins.sort_by_key(|sign_in| (!sign_in.signed_in, Reverse(sign_in.last_used)));
    Ok(sign_ins)
}

/// The folder beside the usual one that holds most of these conversations.
fn home_of<'a>(sessions: &[Session], folders: &'a [SettingsFolder]) -> Option<&'a SettingsFolder> {
    let held = |folder: &SettingsFolder| sessions.iter().filter(|session| session.files.iter().any(|file| file.starts_with(&folder.path))).count();
    let beside = folders.iter().filter(|folder| folder.suggested_name.is_some());
    beside.map(|folder| (held(folder), folder)).filter(|(held, _)| *held > 0).max_by_key(|(held, _)| *held).map(|(_, folder)| folder)
}

fn sessions(sign_in: &Path, folders: &[SettingsFolder], unreadable: &mut Vec<PathBuf>) -> Result<Vec<Session>> {
    let mut sessions = vec![];
    for group in folders_in(sign_in)? {
        for path in entries(&group)?.into_iter().filter(|path| has_extension(path, "json") && name_of(path).is_some_and(|name| name.starts_with(RECORD_PREFIX))) {
            let Some(record) = std::fs::read(&path).ok().and_then(|text| serde_json::from_slice::<Record>(&text).ok()) else {
                unreadable.push(path);
                continue;
            };
            let copies: Vec<&Conversation> =
                folders.iter().flat_map(|folder| &folder.conversations).filter(|found| Some(&found.id) == record.cli_session_id.as_ref()).collect();
            sessions.push(Session {
                record: path,
                title: record.title,
                last_used: record.last_activity_at.map(|at| at / 1000).or_else(|| copies.iter().filter_map(|found| found.last_used).max()),
                files: copies.iter().flat_map(|found| found.files.clone()).collect(),
                conversation: record.cli_session_id,
            });
        }
    }
    sessions.sort_by_key(|session| Reverse(session.last_used));
    Ok(sessions)
}

fn settings_folders(usual: &Path, conversations: &str, accounts: &[&Account]) -> Result<Vec<SettingsFolder>> {
    let (Some(home), Some(prefix)) = (usual.parent(), name_of(usual).map(|name| format!("{name}-"))) else { return Ok(vec![]) };
    let beside = folders_in(home)?.into_iter().filter_map(|path| {
        let name = name_of(&path)?.strip_prefix(&prefix).and_then(readable_name)?;
        Some((path, Some(name)))
    });
    let mut seen = HashSet::new();
    std::iter::once((usual.to_path_buf(), None))
        .chain(beside)
        .filter(|(path, _)| path.join(conversations).is_dir() && path.canonicalize().is_ok_and(|place| seen.insert(place)))
        .map(|(path, suggested_name)| {
            let conversations = conversations_in(&path.join(conversations))?;
            let account = accounts.iter().find(|account| account.config_dir.as_ref() == Some(&path)).map(|account| account.id.clone());
            Ok(SettingsFolder { path, suggested_name, account, last_used: conversations.iter().filter_map(|found| found.last_used).max(), conversations })
        })
        .collect()
}

fn readable_name(suffix: &str) -> Option<String> {
    let words = suffix.split(['-', '_']).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
    let first = words.chars().next()?;
    Some(first.to_uppercase().chain(words.chars().skip(1)).collect())
}

fn conversations_in(folder: &Path) -> Result<Vec<Conversation>> {
    let mut found: BTreeMap<String, Conversation> = BTreeMap::new();
    for project in folders_in(folder)? {
        for path in entries(&project)?.into_iter().filter(|path| has_extension(path, "jsonl")) {
            let Some(id) = path.file_stem().and_then(|stem| stem.to_str()).filter(|id| !id.starts_with(HELPER_PREFIX)) else { continue };
            let conversation = found.entry(id.to_string()).or_insert_with(|| Conversation { id: id.to_string(), files: vec![], last_used: None, listed: false });
            conversation.last_used = conversation.last_used.max(modified(&path));
            conversation.files.push(path);
        }
    }
    Ok(found.into_values().collect())
}

fn modified(path: &Path) -> Option<u64> {
    let at = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(at.duration_since(UNIX_EPOCH).ok()?.as_secs())
}

fn entries(folder: &Path) -> Result<Vec<PathBuf>> {
    let found = match std::fs::read_dir(folder) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(vec![]),
        found => found.and_then(|entries| entries.map(|entry| entry.map(|e| e.path())).collect::<std::io::Result<Vec<_>>>()),
    };
    let mut paths = found.with_context(|| format!("reading {}", folder.display()))?;
    paths.sort();
    Ok(paths)
}

fn folders_in(folder: &Path) -> Result<Vec<PathBuf>> {
    Ok(entries(folder)?.into_iter().filter(|path| path.is_dir()).collect())
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension().is_some_and(|found| found == extension)
}

fn name_of(path: &Path) -> Option<String> {
    Some(path.file_name()?.to_str()?.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_copy::AppCopy;
    use crate::system::{InstalledApp, KeychainPrompt, Process};
    use std::collections::BTreeMap;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A Mac with files and nothing else: any attempt to act on it fails the test.
    struct Mac(PathBuf);

    impl Mac {
        fn new() -> Self {
            static MADE: AtomicUsize = AtomicUsize::new(0);
            let home = std::env::temp_dir().join(format!("twiins-discovery-{}-{}", std::process::id(), MADE.fetch_add(1, Ordering::Relaxed)));
            std::fs::create_dir_all(&home).unwrap();
            Mac(home.canonicalize().unwrap())
        }

        fn twiins(&self) -> Twiins<&Mac> {
            Twiins::with_root(self, self.0.join("Twiins"))
        }

        fn discover(&self) -> Discovery {
            self.twiins().discover("claude").unwrap()
        }

        fn write(&self, path: &str, text: &str) -> PathBuf {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            path
        }

        fn sign_in(&self, sign_in: &str) {
            self.write("Library/Application Support/Claude/config.json", &format!(r#"{{"lastKnownAccountUuid":"{sign_in}"}}"#));
        }

        fn record(&self, sign_in: &str, name: &str, text: &str) -> PathBuf {
            self.write(&format!("Library/Application Support/Claude/claude-code-sessions/{sign_in}/org/{name}.json"), text)
        }
    }

    impl Drop for Mac {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    impl System for &Mac {
        fn home(&self) -> PathBuf {
            self.0.clone()
        }
        fn preferred_language(&self) -> String {
            "en".into()
        }
        fn installed_apps(&self) -> Vec<InstalledApp> {
            vec![]
        }
        fn processes(&self) -> Vec<Process> {
            vec![]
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
        fn copy_folder(&self, _: &Path, _: &Path) -> Result<()> {
            unreachable!()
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
    fn finds_the_current_sign_in_and_the_ones_used_before() {
        let mac = Mac::new();
        mac.sign_in("acct-now");
        mac.record("acct-now", "local_a", r#"{"title":"Menu","lastActivityAt":1700000000000}"#);
        mac.record("acct-now", "local_b", r#"{"title":"Budget","lastActivityAt":1700000500000}"#);
        mac.record("acct-before", "local_c", r#"{"title":"Catalogue","lastActivityAt":1600000000000}"#);

        let sign_ins = mac.discover().sign_ins;

        let summary: Vec<_> = sign_ins.iter().map(|a| (a.id.as_str(), a.signed_in, a.last_used)).collect();
        assert_eq!(summary, [("acct-now", true, Some(1700000500)), ("acct-before", false, Some(1600000000))]);
        let titles: Vec<_> = sign_ins[0].sessions.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["Budget", "Menu"], "latest first");
    }

    #[test]
    fn a_sign_in_without_sessions_still_counts() {
        let mac = Mac::new();
        mac.sign_in("acct-new");
        let sign_ins = mac.discover().sign_ins;
        assert_eq!(sign_ins, [SignIn { id: "acct-new".into(), signed_in: true, account: None, settings_folder: None, sessions: vec![], last_used: None }]);
    }

    #[test]
    fn a_mac_without_claude_has_nothing_to_show() {
        assert_eq!(Mac::new().discover(), Discovery::default());
    }

    #[test]
    fn says_which_listed_sessions_have_a_conversation_and_which_do_not() {
        let mac = Mac::new();
        mac.record("acct", "local_a", r#"{"cliSessionId":"one","title":"Kept","lastActivityAt":3000}"#);
        mac.record("acct", "local_b", r#"{"cliSessionId":"gone","title":"Without a file","lastActivityAt":2000}"#);
        mac.record("acct", "local_c", r#"{"title":"Never started","lastActivityAt":1000}"#);
        let usual = mac.write(".claude/projects/-work/one.jsonl", "{}");
        let elsewhere = mac.write(".claude-studio/projects/-work/one.jsonl", "{}");

        let sign_ins = mac.discover().sign_ins;

        let files: Vec<_> = sign_ins[0].sessions.iter().map(|s| (s.title.as_str(), s.files.clone())).collect();
        assert_eq!(files, [("Kept", vec![usual, elsewhere]), ("Without a file", vec![]), ("Never started", vec![])]);
    }

    #[test]
    fn finds_conversations_that_no_list_shows() {
        let mac = Mac::new();
        mac.record("acct", "local_a", r#"{"cliSessionId":"listed","title":"Menu"}"#);
        mac.write(".claude/projects/-work/listed.jsonl", "{}");
        let file = mac.write(".claude/projects/-work/terminal.jsonl", "{}");
        mac.write(".claude/projects/-work/terminal/subagents/agent-1.jsonl", "{}");
        mac.write(".claude/projects/-work/agent-2.jsonl", "{}");

        let folder = &mac.discover().settings_folders[0];

        let unlisted: Vec<_> = folder.conversations.iter().filter(|c| !c.listed).map(|c| (c.id.as_str(), c.files.clone())).collect();
        assert_eq!(unlisted, [("terminal", vec![file])]);
        assert_eq!(folder.conversations.len(), 2);
        assert!(folder.conversations.iter().all(|c| c.last_used.is_some()) && folder.last_used.is_some());
    }

    #[test]
    fn suggests_a_name_for_each_settings_folder_already_made() {
        let mac = Mac::new();
        mac.write(".claude/projects/-work/a.jsonl", "{}");
        mac.write(".claude-studio/projects/-work/b.jsonl", "{}");
        mac.write(".claude-side-work/projects/-work/c.jsonl", "{}");
        mac.write(".claude-other-tool/settings.json", "{}");
        mac.write(".claude-notes", "a file");
        std::os::unix::fs::symlink(mac.0.join(".claude"), mac.0.join(".claude-link")).unwrap();

        let found = mac.discover().settings_folders;

        let names: Vec<_> = found.iter().map(|f| (f.path.strip_prefix(&mac.0).unwrap().to_str().unwrap(), f.suggested_name.as_deref())).collect();
        assert_eq!(names, [(".claude", None), (".claude-side-work", Some("Side work")), (".claude-studio", Some("Studio"))]);
    }

    #[test]
    fn follows_a_settings_folder_kept_somewhere_else() {
        let mac = Mac::new();
        mac.write("dotfiles/claude/projects/-work/a.jsonl", "{}");
        std::os::unix::fs::symlink(mac.0.join("dotfiles/claude"), mac.0.join(".claude")).unwrap();
        let found = mac.discover().settings_folders;
        assert_eq!(found.iter().map(|f| f.path.clone()).collect::<Vec<_>>(), [mac.0.join(".claude")]);
    }

    #[test]
    fn reports_a_damaged_record_and_keeps_the_rest() {
        let mac = Mac::new();
        let damaged = mac.record("acct", "local_a", "{ not json");
        mac.record("acct", "local_b", r#"{"title":"Menu"}"#);
        let found = mac.discover();
        assert_eq!(found.unreadable, [damaged]);
        assert_eq!(found.sign_ins[0].sessions.len(), 1);
    }

    #[test]
    fn fails_instead_of_showing_nothing_when_a_folder_cannot_be_read() {
        use std::os::unix::fs::PermissionsExt;
        let mac = Mac::new();
        mac.record("acct", "local_a", r#"{"title":"Menu"}"#);
        let sign_in = mac.0.join("Library/Application Support/Claude/claude-code-sessions/acct");
        std::fs::set_permissions(&sign_in, std::fs::Permissions::from_mode(0o000)).unwrap();
        let outcome = mac.twiins().discover("claude");
        std::fs::set_permissions(&sign_in, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(outcome.is_err());
    }

    #[test]
    fn a_record_without_a_date_takes_it_from_its_conversation() {
        let mac = Mac::new();
        mac.record("acct", "local_a", r#"{"cliSessionId":"one","title":"Menu"}"#);
        let file = mac.write(".claude/projects/-work/one.jsonl", "{}");
        let then = UNIX_EPOCH + std::time::Duration::from_secs(1500000000);
        std::fs::File::options().write(true).open(file).unwrap().set_modified(then).unwrap();
        assert_eq!(mac.discover().sign_ins[0].last_used, Some(1500000000));
    }

    #[test]
    fn a_removed_account_leaves_its_settings_folder_free() {
        let mac = Mac::new();
        let twiins = mac.twiins();
        for name in ["Studio", "Garden"] {
            let new = crate::NewAccount { app: "claude", name, colour: "blue", existing_data_dir: None, existing_config_dir: None };
            let made = twiins.add_account(new).unwrap();
            std::fs::create_dir_all(made.config_dir.unwrap().join("projects")).unwrap();
        }
        twiins.remove_account("garden").unwrap();
        mac.write(".claude-workshop/projects/-work/a.jsonl", "{}");

        let found = mac.discover().settings_folders;

        let owners: Vec<_> = found.iter().map(|f| (f.suggested_name.as_deref().unwrap(), f.account.as_deref())).collect();
        assert_eq!(owners, [("Garden", None), ("Studio", Some("studio")), ("Workshop", None)]);
    }

    #[test]
    fn a_conversation_in_another_accounts_list_is_listed() {
        let mac = Mac::new();
        let new = crate::NewAccount { app: "claude", name: "Studio", colour: "blue", existing_data_dir: None, existing_config_dir: None };
        let account = mac.twiins().add_account(new).unwrap();
        let record = account.data_dir.join("claude-code-sessions/acct/org/local_a.json");
        mac.write(record.strip_prefix(&mac.0).unwrap().to_str().unwrap(), r#"{"cliSessionId":"one","title":"Menu"}"#);
        mac.write(".claude/projects/-work/one.jsonl", "{}");
        let found = mac.discover();
        assert!(found.settings_folders[0].conversations[0].listed);
        assert_eq!(found.sign_ins, []);
    }

    #[test]
    fn looking_changes_no_file() {
        fn everything(folder: &Path) -> Vec<(PathBuf, Option<Vec<u8>>, std::time::SystemTime)> {
            entries(folder).unwrap().into_iter().flat_map(|path| {
                let changed = std::fs::metadata(&path).unwrap().modified().unwrap();
                let inside = if path.is_dir() { everything(&path) } else { vec![] };
                std::iter::once((path.clone(), std::fs::read(&path).ok(), changed)).chain(inside)
            }).collect()
        }
        let mac = Mac::new();
        mac.sign_in("acct");
        mac.record("acct", "local_a", r#"{"cliSessionId":"one","title":"Menu"}"#);
        mac.record("acct", "local_b", "{ not json");
        mac.write(".claude/projects/-work/one.jsonl", "{}");
        mac.write(".claude-studio/projects/-work/two.jsonl", "{}");
        let before = everything(&mac.0);
        mac.discover();
        assert_eq!(everything(&mac.0), before);
    }

    #[test]
    fn a_sign_in_already_on_the_list_is_not_new() {
        let mac = Mac::new();
        mac.record("acct-studio", "local_a", r#"{"title":"Menu"}"#);
        mac.record("acct-other", "local_b", r#"{"title":"Budget"}"#);
        let new = crate::NewAccount { app: "claude", name: "Studio", colour: "blue", existing_data_dir: None, existing_config_dir: None };
        let account = mac.twiins().add_account(new).unwrap();
        std::fs::write(account.data_dir.join("config.json"), r#"{"lastKnownAccountUuid":"acct-studio"}"#).unwrap();
        let mut found: Vec<_> = mac.discover().sign_ins.into_iter().map(|a| (a.id, a.account)).collect();
        found.sort();
        assert_eq!(found, [("acct-other".into(), None), ("acct-studio".into(), Some("studio".to_string()))]);
    }

    #[test]
    fn a_sign_in_whose_conversations_an_account_already_holds_is_not_new() {
        let mac = Mac::new();
        mac.record("acct", "local_one", r#"{"cliSessionId":"one","title":"Menu"}"#);
        mac.write(".claude-studio/projects/-work/one.jsonl", "{}");
        let new = crate::NewAccount { app: "claude", name: "Studio", colour: "blue", existing_data_dir: None, existing_config_dir: Some(mac.0.join(".claude-studio")) };
        let account = mac.twiins().add_account(new).unwrap();
        let found = || mac.discover().sign_ins.into_iter().map(|a| (a.account, a.settings_folder)).next().unwrap();

        assert_eq!(found(), (Some("studio".into()), None));

        std::fs::write(account.data_dir.join("config.json"), r#"{"lastKnownAccountUuid":"someone-else"}"#).unwrap();
        assert_eq!(found(), (None, None));
    }

    #[test]
    fn suggests_the_settings_folder_that_already_holds_the_conversations_of_a_sign_in() {
        let mac = Mac::new();
        for (sign_in, id) in [("acct-a", "one"), ("acct-a", "two"), ("acct-a", "three"), ("acct-b", "four")] {
            mac.record(sign_in, &format!("local_{id}"), &format!(r#"{{"cliSessionId":"{id}","title":"Menu"}}"#));
            mac.write(&format!(".claude/projects/-work/{id}.jsonl"), "{}");
        }
        mac.write(".claude-garden/projects/-work/one.jsonl", "{}");
        mac.write(".claude-studio/projects/-work/two.jsonl", "{}");
        mac.write(".claude-studio/projects/-work/three.jsonl", "{}");
        let mut found: Vec<_> = mac.discover().sign_ins.into_iter().map(|a| (a.id, a.settings_folder)).collect();
        found.sort();
        assert_eq!(found, [("acct-a".into(), Some(mac.0.join(".claude-studio"))), ("acct-b".into(), None)]);
    }
}
