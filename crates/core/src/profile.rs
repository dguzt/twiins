use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub colour: String,
    pub app: String,
    pub data_dir: PathBuf,
    #[serde(default)]
    pub config_dir: Option<PathBuf>,
    #[serde(default)]
    pub adopted: bool,
    #[serde(default)]
    pub last_opened_at: u64,
    /// Folders Twiins made for this profile, the only ones it may move to the Trash.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub created_folders: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_terminal_command: bool,
}

/// Whether sign-in links come to Twiins. `Automatic` turns them on with the second account.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LinkRouting {
    #[default]
    Automatic,
    On,
    Off,
}

/// Older versions kept a yes or no, where no also meant never chosen.
fn link_routing<'de, D: serde::Deserializer<'de>>(source: D) -> Result<LinkRouting, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Older(bool),
        Current(LinkRouting),
    }
    Ok(match Stored::deserialize(source)? {
        Stored::Older(true) => LinkRouting::On,
        Stored::Older(false) => LinkRouting::Automatic,
        Stored::Current(routing) => routing,
    })
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct ProfileFile {
    #[serde(default)]
    pub profiles: Vec<Profile>,
    #[serde(default, alias = "links_claimed", deserialize_with = "link_routing")]
    pub link_routing: LinkRouting,
    #[serde(default)]
    pub language: Option<String>,
    /// Profiles taken off the list whose folders Twiins made are still on disk.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<Profile>,
}

pub enum Loaded {
    Ok(ProfileFile),
    Missing,
    Damaged { backup: PathBuf },
}

pub fn load(path: &Path) -> Result<Loaded> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Loaded::Missing),
        Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
    };
    match serde_json::from_str(&text) {
        Ok(file) => Ok(Loaded::Ok(file)),
        Err(_) => {
            let backup = path.with_extension("damaged.json");
            std::fs::copy(path, &backup).with_context(|| format!("backing up {}", path.display()))?;
            Ok(Loaded::Damaged { backup })
        }
    }
}

pub fn save(path: &Path, file: &ProfileFile) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let staged = path.with_extension("json.tmp");
    std::fs::write(&staged, serde_json::to_string_pretty(file)?)?;
    std::fs::rename(&staged, path).with_context(|| format!("writing {}", path.display()))
}

/// Lowercase letters, digits and single hyphens only, so it is safe as a folder name and an id.
pub fn slug(text: &str, fallback: &str) -> String {
    let mut slug: String = text
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    while slug.contains("--") {
        slug = slug.replace("--", "-");
    }
    let slug = slug.trim_matches('-');
    if slug.is_empty() { fallback.to_string() } else { slug.to_string() }
}

pub fn unique_id(name: &str, taken: &[Profile], folder_taken: impl Fn(&str) -> bool) -> String {
    let base = slug(name, "profile");
    let mut candidate = base.to_string();
    let mut suffix = 2;
    while taken.iter().any(|profile| profile.id == candidate) || folder_taken(&candidate) {
        candidate = format!("{base}-{suffix}");
        suffix += 1;
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(id: &str) -> Profile {
        Profile {
            id: id.into(),
            name: id.into(),
            colour: "blue".into(),
            app: "claude".into(),
            data_dir: PathBuf::from("/tmp/x"),
            config_dir: None,
            adopted: false,
            last_opened_at: 0,
            created_folders: vec![],
            no_terminal_command: false,
        }
    }

    #[test]
    fn ids_are_slugs_and_unique() {
        assert_eq!(unique_id("My Work!", &[], |_| false), "my-work");
        assert_eq!(unique_id("work", &[profile("work")], |_| false), "work-2");
        assert_eq!(unique_id("***", &[], |_| false), "profile");
        assert_eq!(unique_id("acme", &[], |id| id == "acme"), "acme-2");
    }

    #[test]
    fn save_then_load_round_trips() {
        let dir = std::env::temp_dir().join(format!("twiins-test-{}", std::process::id()));
        let path = dir.join("profiles.json");
        let file = ProfileFile { profiles: vec![profile("work")], link_routing: LinkRouting::Off, language: Some("pt".into()), removed: vec![profile("old")] };
        save(&path, &file).unwrap();
        match load(&path).unwrap() {
            Loaded::Ok(loaded) => assert_eq!(loaded, file),
            _ => panic!("expected a readable file"),
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn damaged_file_is_backed_up_not_lost() {
        let dir = std::env::temp_dir().join(format!("twiins-test-damaged-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("profiles.json");
        std::fs::write(&path, "{ not json").unwrap();
        match load(&path).unwrap() {
            Loaded::Damaged { backup } => assert_eq!(std::fs::read_to_string(backup).unwrap(), "{ not json"),
            _ => panic!("expected damaged"),
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_choice_about_links_survives_from_older_versions() {
        let read = |text: &str| serde_json::from_str::<ProfileFile>(text).unwrap().link_routing;
        assert_eq!(read(r#"{"links_claimed":true}"#), LinkRouting::On);
        assert_eq!(read(r#"{"links_claimed":false}"#), LinkRouting::Automatic);
        assert_eq!(read("{}"), LinkRouting::Automatic);
    }
}
