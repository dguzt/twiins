use anyhow::{Context, Result};
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

const MARK: &str = "#!/bin/sh\n# Created by Twiins";

pub struct Command {
    pub name: String,
    pub script: String,
}

/// `~/.claude` becomes `~/.claude-acme`.
pub fn beside(usual: &Path, id: &str) -> PathBuf {
    let mut name = usual.as_os_str().to_owned();
    name.push(format!("-{id}"));
    PathBuf::from(name)
}

pub fn shown(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

pub fn instructions(template: &str, profile: &str, folder: &str, usual: &str) -> String {
    template.replace("{profile}", profile).replace("{folder}", folder).replace("{usual}", usual)
}

pub fn command(base: &str, id: &str, profile_name: &str, env: &[(String, PathBuf)], home: &Path) -> Command {
    let label: String = profile_name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let assignments: Vec<String> = env.iter().map(|(key, path)| format!("{key}={}", quoted(path, home))).collect();
    Command {
        name: format!("{base}-{id}"),
        script: format!("{MARK} for the profile \"{label}\". It goes away with the profile.\n{} exec {base} \"$@\"\n", assignments.join(" ")),
    }
}

fn quoted(path: &Path, home: &Path) -> String {
    let plain = |text: &str| !text.contains(['"', '$', '`', '\\']);
    match path.strip_prefix(home).ok().and_then(Path::to_str) {
        Some(rest) if plain(rest) => format!("\"$HOME/{rest}\""),
        _ => format!("'{}'", path.display().to_string().replace('\'', r"'\''")),
    }
}

/// Writes the wanted commands and removes Twiins' own commands that are no longer wanted. Files Twiins did not write stay.
pub fn sync(bin: &Path, wanted: &[Command]) -> Result<()> {
    if wanted.is_empty() && !bin.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(bin).with_context(|| format!("creating {}", bin.display()))?;
    for command in wanted {
        let path = bin.join(&command.name);
        let current = std::fs::read_to_string(&path).ok();
        if current.as_deref() == Some(command.script.as_str()) || is_taken(bin, &command.name) {
            continue;
        }
        std::fs::write(&path, &command.script).with_context(|| format!("writing {}", path.display()))?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
    }
    for entry in std::fs::read_dir(bin)?.flatten() {
        let path = entry.path();
        let still_wanted = wanted.iter().any(|command| entry.file_name() == command.name.as_str());
        if !still_wanted && path.is_file() && written_by_twiins(&path) {
            std::fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
        }
    }
    Ok(())
}

pub fn is_taken(bin: &Path, name: &str) -> bool {
    let path = bin.join(name);
    path.exists() && !written_by_twiins(&path)
}

/// Copies `from` into `to`, leaving every file already in `to` as it is.
pub fn copy_missing(from: &Path, to: &Path) -> Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to).with_context(|| format!("creating {}", to.display()))?;
        for entry in std::fs::read_dir(from)?.flatten() {
            copy_missing(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else if !to.exists() {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        place(to, |partial| std::fs::copy(from, partial).map(|_| ())).with_context(|| format!("copying {}", from.display()))?;
    }
    Ok(())
}

pub fn write_missing(to: &Path, text: &[u8]) -> Result<()> {
    if to.exists() {
        return Ok(());
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    place(to, |partial| std::fs::write(partial, text)).with_context(|| format!("writing {}", to.display()))
}

/// Fills a file beside `to` and gives it the name only when whole, never replacing a file that appeared meanwhile.
fn place(to: &Path, fill: impl FnOnce(&Path) -> std::io::Result<()>) -> std::io::Result<()> {
    let mut partial = to.as_os_str().to_owned();
    partial.push(".twiins-partial");
    let partial = PathBuf::from(partial);
    let placed = fill(&partial).and_then(|()| match std::fs::hard_link(&partial, to) {
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        linked => linked,
    });
    let _ = std::fs::remove_file(&partial);
    placed
}

fn written_by_twiins(path: &Path) -> bool {
    let mut start = [0u8; MARK.len()];
    std::fs::File::open(path).and_then(|mut file| file.read_exact(&mut start)).is_ok() && start == MARK.as_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_outside_home_or_with_shell_characters_are_single_quoted() {
        let home = Path::new("/Users/me");
        assert_eq!(quoted(Path::new("/Users/me/.claude-acme"), home), "\"$HOME/.claude-acme\"");
        assert_eq!(quoted(Path::new("/Volumes/it's"), home), r"'/Volumes/it'\''s'");
        assert_eq!(quoted(Path::new("/Users/me/$x"), home), "'/Users/me/$x'");
    }

    #[test]
    fn a_name_cannot_break_out_of_the_comment_line() {
        let made = command("claude", "x", "evil\nrm -rf ~", &[], Path::new("/h"));
        assert_eq!(made.script.lines().count(), 3);
    }
}
