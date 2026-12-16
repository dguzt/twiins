use crate::account::Account;
use crate::recipe::Recipe;
use crate::system::Process;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub(crate) fn render(template: &str, account: &Account) -> String {
    let config_dir = account.config_dir.as_deref().unwrap_or(Path::new(""));
    template
        .replace("{data_dir}", &account.data_dir.to_string_lossy())
        .replace("{config_dir}", &config_dir.to_string_lossy())
}

pub fn launch_plan(account: &Account, recipe: &Recipe) -> (Vec<String>, BTreeMap<String, String>) {
    if account.adopted {
        return (Vec::new(), BTreeMap::new());
    }
    let args = recipe.isolation.launch_args.iter().map(|arg| render(arg, account)).collect();
    let env = recipe
        .isolation
        .env
        .iter()
        .filter(|(_, value)| account.config_dir.is_some() || !value.contains("{config_dir}"))
        .map(|(name, value)| (name.clone(), render(value, account)))
        .collect();
    (args, env)
}

fn data_dir_template(recipe: &Recipe) -> Option<&String> {
    recipe.isolation.launch_args.iter().find(|arg| arg.contains("{data_dir}"))
}

pub(crate) fn contains_whole_argument(command: &str, argument: &str) -> bool {
    command.match_indices(argument).any(|(start, _)| {
        let rest = &command[start + argument.len()..];
        rest.is_empty() || rest.starts_with(' ')
    })
}

pub(crate) fn running_pid(
    account: &Account,
    recipe: &Recipe,
    executables: &[PathBuf],
    processes: &[Process],
    default_data_dir: Option<&Path>,
) -> Option<i32> {
    let started_from = |command: &str| {
        executables.iter().any(|executable| {
            let executable = executable.to_string_lossy();
            command == executable || command.starts_with(&format!("{executable} "))
        })
    };
    let template = data_dir_template(recipe)?;
    let flag_prefix = template.split("{data_dir}").next().unwrap_or("");
    let own_argument = render(template, account);
    let uses_default_folder = account.adopted || default_data_dir == Some(account.data_dir.as_path());
    processes
        .iter()
        .filter(|process| started_from(&process.command))
        .find(|process| {
            contains_whole_argument(&process.command, &own_argument)
                || (uses_default_folder && !process.command.contains(flag_prefix))
        })
        .map(|process| process.pid)
}

/// The account's own copy running on a folder that is not the account's.
pub(crate) fn astray_pid(account: &Account, recipe: &Recipe, copy: &Path, processes: &[Process]) -> Option<i32> {
    let template = data_dir_template(recipe)?;
    let flag_prefix = template.split("{data_dir}").next().unwrap_or("");
    let own_argument = render(template, account);
    let copy = copy.to_string_lossy();
    processes
        .iter()
        .find(|process| {
            let Some(arguments) = process.command.strip_prefix(&*copy) else { return false };
            let names_a_folder = arguments.starts_with(' ') && arguments.contains(flag_prefix);
            arguments.is_empty() || (names_a_folder && !contains_whole_argument(arguments, &own_argument))
        })
        .map(|process| process.pid)
}

pub(crate) fn started_without_own_folder(recipe: &Recipe, pid: i32, processes: &[Process]) -> bool {
    let Some(template) = data_dir_template(recipe) else { return false };
    let flag_prefix = template.split("{data_dir}").next().unwrap_or("");
    processes.iter().any(|process| process.pid == pid && !process.command.contains(flag_prefix))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::InstalledApp;

    fn claude() -> (Recipe, InstalledApp) {
        let recipe = crate::recipe::bundled().unwrap().into_iter().find(|r| r.id == "claude").unwrap();
        let app = InstalledApp {
            bundle_id: recipe.bundle_id.clone(),
            name: "Claude".into(),
            path: "/Applications/Claude.app".into(),
            executable: "/Applications/Claude.app/Contents/MacOS/Claude".into(),
            version: None,
            electron: true,
        };
        (recipe, app)
    }

    fn account(data_dir: &str) -> Account {
        Account {
            id: "work".into(),
            name: "Work".into(),
            colour: "blue".into(),
            app: "claude".into(),
            data_dir: data_dir.into(),
            config_dir: Some("/home/.claude-work".into()),
            adopted: false,
            last_opened_at: 0,
            created_folders: vec![],
            no_terminal_command: false,
        }
    }

    #[test]
    fn copy_opened_outside_twiins_belongs_to_the_account_on_the_default_folder() {
        let (recipe, app) = claude();
        let default_dir = Path::new("/home/Library/Application Support/Claude");
        let opened_from_dock = [Process { pid: 7, command: "/Applications/Claude.app/Contents/MacOS/Claude".into() }];

        let on_default = account("/home/Library/Application Support/Claude");
        assert_eq!(running_pid(&on_default, &recipe, &[app.executable.clone()], &opened_from_dock, Some(default_dir)), Some(7));

        assert!(started_without_own_folder(&recipe, 7, &opened_from_dock));
        let elsewhere = account("/home/other");
        assert_eq!(running_pid(&elsewhere, &recipe, &[app.executable], &opened_from_dock, Some(default_dir)), None);
    }

    #[test]
    fn similar_folder_names_do_not_match_each_other() {
        assert!(contains_whole_argument("app --user-data-dir=/p/work", "--user-data-dir=/p/work"));
        assert!(contains_whole_argument("app --user-data-dir=/p/work --x", "--user-data-dir=/p/work"));
        assert!(!contains_whole_argument("app --user-data-dir=/p/work-2", "--user-data-dir=/p/work"));
    }
}
