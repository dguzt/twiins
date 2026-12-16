use anyhow::{bail, Context, Result};
use include_dir::{include_dir, Dir};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

static BUNDLED_RECIPES: Dir = include_dir!("$CARGO_MANIFEST_DIR/../../recipes");

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Recipe {
    pub id: String,
    pub name: String,
    pub bundle_id: String,
    #[serde(default)]
    pub framework: Option<String>,
    pub isolation: Isolation,
    #[serde(default)]
    pub links: Links,
    #[serde(default)]
    pub updates: Updates,
    #[serde(default)]
    pub account_folder: AccountFolder,
    pub evidence: Evidence,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Isolation {
    pub strategy: Strategy,
    #[serde(default)]
    pub launch_args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub default_data_dir: Option<String>,
    #[serde(default)]
    pub default_config_dir: Option<String>,
    /// Accounts off the app's usual folder open from a copy with their own name and icon.
    #[serde(default)]
    pub own_icon_copy: bool,
    /// Keychain service whose saved items a copy must be allowed to read.
    #[serde(default)]
    pub keychain_service: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

/// What an account's own settings folder gets: a terminal command that opens the app's tool on it, and a note for the app.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct AccountFolder {
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub instructions_file: Option<String>,
    /// Placeholders: {account}, {folder}, {usual}.
    #[serde(default)]
    pub instructions: Option<String>,
    /// Where the settings folder keeps one `.jsonl` file per session, one folder down.
    #[serde(default)]
    pub sessions_folder: Option<String>,
    /// Folder in the data folder with one record per session the app lists, grouped by account, and the field naming the session.
    #[serde(default)]
    pub session_records: Option<String>,
    #[serde(default)]
    pub session_record_key: Option<String>,
    /// Folder in the data folder that records may point into.
    #[serde(default)]
    pub session_notes: Option<String>,
    /// File beside the records that says which ones are archived.
    #[serde(default)]
    pub session_index: Option<String>,
    /// Folder in the settings folder with one folder per session, named after it.
    #[serde(default)]
    pub file_history: Option<String>,
    /// Folder beside a project's conversations with what the app remembers of it.
    #[serde(default)]
    pub project_memory: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Strategy {
    DataDirFlag,
    Env,
    HomeOverride,
    Unsupported,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct Links {
    #[serde(default)]
    pub schemes: Vec<String>,
    #[serde(default)]
    pub reclaimed_on_launch: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct Updates {
    #[serde(default)]
    pub blocked_by_running_copies: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Evidence {
    pub status: Status,
    #[serde(default)]
    pub tested_version: Option<String>,
    #[serde(default)]
    pub tested_on: Option<String>,
    #[serde(default)]
    pub tested_date: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Verified,
    Reported,
    Untested,
    Broken,
}

impl Recipe {
    pub fn parse(text: &str) -> Result<Recipe> {
        let recipe: Recipe = toml::from_str(text).context("recipe is not valid TOML for the recipe format")?;
        recipe.validate()?;
        Ok(recipe)
    }

    pub fn validate(&self) -> Result<()> {
        let id_is_slug = !self.id.is_empty()
            && self.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !id_is_slug {
            bail!("recipe id '{}' must use only lowercase letters, digits and hyphens", self.id);
        }
        if self.name.trim().is_empty() {
            bail!("recipe '{}' needs a name", self.id);
        }
        if !self.bundle_id.contains('.') {
            bail!("recipe '{}' needs a bundle_id such as com.example.app", self.id);
        }
        match self.isolation.strategy {
            Strategy::DataDirFlag => {
                if !self.isolation.launch_args.iter().any(|arg| arg.contains("{data_dir}")) {
                    bail!("recipe '{}' uses data-dir-flag but no launch argument contains {{data_dir}}", self.id);
                }
            }
            Strategy::Unsupported => {
                if self.isolation.reason.as_deref().unwrap_or("").trim().is_empty() {
                    bail!("recipe '{}' is unsupported and must give a reason", self.id);
                }
            }
            Strategy::Env | Strategy::HomeOverride => {}
        }
        if self.isolation.own_icon_copy && self.isolation.strategy != Strategy::DataDirFlag {
            bail!("recipe '{}' can only use own_icon_copy with data-dir-flag", self.id);
        }
        if self.evidence.status == Status::Verified && self.evidence.tested_version.is_none() {
            bail!("recipe '{}' is verified and must state tested_version", self.id);
        }
        Ok(())
    }

    pub fn supports_config_dir(&self) -> bool {
        self.isolation.env.values().any(|value| value.contains("{config_dir}"))
            || self.isolation.launch_args.iter().any(|arg| arg.contains("{config_dir}"))
    }
}

pub fn bundled() -> Result<Vec<Recipe>> {
    let mut recipes = Vec::new();
    for file in BUNDLED_RECIPES.files() {
        if file.path().extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let text = file.contents_utf8().context("bundled recipe is not UTF-8")?;
        let recipe = Recipe::parse(text).with_context(|| format!("in {}", file.path().display()))?;
        recipes.push(recipe);
    }
    recipes.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(recipes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r#"
id = "demo"
name = "Demo"
bundle_id = "com.example.demo"
[isolation]
strategy = "data-dir-flag"
launch_args = ["--user-data-dir={data_dir}"]
[evidence]
status = "reported"
"#;

    #[test]
    fn bundled_recipes_are_valid_and_include_claude() {
        let recipes = bundled().unwrap();
        let claude = recipes.iter().find(|r| r.id == "claude").unwrap();
        assert_eq!(claude.links.schemes, vec!["claude"]);
        assert!(claude.supports_config_dir());
    }

    #[test]
    fn parses_a_minimal_recipe() {
        let recipe = Recipe::parse(MINIMAL).unwrap();
        assert_eq!(recipe.isolation.strategy, Strategy::DataDirFlag);
        assert!(!recipe.supports_config_dir());
    }

    #[test]
    fn rejects_data_dir_flag_without_placeholder() {
        let text = MINIMAL.replace("{data_dir}", "/fixed");
        assert!(Recipe::parse(&text).is_err());
    }

    #[test]
    fn rejects_unsupported_without_reason() {
        let text = MINIMAL.replace("data-dir-flag", "unsupported");
        assert!(Recipe::parse(&text).is_err());
    }

    #[test]
    fn rejects_verified_without_tested_version() {
        let text = MINIMAL.replace("reported", "verified");
        assert!(Recipe::parse(&text).is_err());
    }

    #[test]
    fn rejects_ids_that_are_not_slugs() {
        let text = MINIMAL.replace("id = \"demo\"", "id = \"Demo App\"");
        assert!(Recipe::parse(&text).is_err());
    }
}
