//! The few facts Twiins reads from an app's own settings file. Nothing here is stored or shown.
use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Default, Deserialize)]
pub struct AppState {
    #[serde(rename = "lastKnownAccountUuid")]
    pub account: Option<String>,
    #[serde(rename = "updaterRunningInstance")]
    running: Option<RunningCopy>,
    #[serde(rename = "updaterStagedPayloadKind")]
    staged: Option<StagedUpdate>,
}

#[derive(Debug, Deserialize)]
struct RunningCopy {
    pid: i32,
    #[serde(rename = "appVersion")]
    version: String,
}

#[derive(Debug, Deserialize)]
struct StagedUpdate {
    version: String,
}

pub fn read(data_dir: &Path) -> AppState {
    std::fs::read_to_string(data_dir.join("config.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn parts(version: &str) -> Vec<u64> {
    version.split('.').map(|part| part.parse().unwrap_or(0)).collect()
}

pub fn is_newer(version: &str, than: &str) -> bool {
    parts(version) > parts(than)
}

impl AppState {
    /// The version the copy with this process id started on, when the installed app is newer.
    pub fn outdated_version(&self, pid: i32, installed: &str) -> Option<&str> {
        self.running
            .as_ref()
            .filter(|copy| copy.pid == pid && is_newer(installed, &copy.version))
            .map(|copy| copy.version.as_str())
    }

    pub fn update_waiting(&self, installed: &str) -> Option<&str> {
        self.staged.as_ref().filter(|update| is_newer(&update.version, installed)).map(|update| update.version.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number_not_by_text() {
        assert!(is_newer("6.28899.10", "6.28899.9"));
        assert!(!is_newer("6.28899.6", "6.28899.6"));
    }

    #[test]
    fn a_missing_or_unreadable_file_means_nothing_is_known() {
        let state = read(Path::new("/nowhere"));
        assert!(state.account.is_none() && state.outdated_version(1, "2.0").is_none() && state.update_waiting("1.0").is_none());
    }
}
