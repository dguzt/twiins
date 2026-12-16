use crate::app_copy::AppCopy;
use crate::error::UserError;
use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq)]
pub struct InstalledApp {
    pub bundle_id: String,
    pub name: String,
    pub path: PathBuf,
    pub executable: PathBuf,
    pub version: Option<String>,
    pub electron: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Process {
    pub pid: i32,
    pub command: String,
}

/// What the person reads before macOS asks for their password.
#[derive(Debug, Clone, PartialEq)]
pub struct KeychainPrompt {
    pub explanation: String,
    pub proceed: String,
    pub cancel: String,
}

pub trait System {
    fn installed_apps(&self) -> Vec<InstalledApp>;
    fn processes(&self) -> Vec<Process>;
    /// Process ids that own on-screen windows, front to back.
    fn window_order(&self) -> Vec<i32>;
    fn launch(&self, app: &InstalledApp, args: &[String], env: &BTreeMap<String, String>) -> Result<()>;
    fn bring_to_front(&self, pid: i32) -> Result<()>;
    fn quit(&self, pid: i32);
    fn copy_folder(&self, from: &Path, to: &Path) -> Result<()>;
    /// Builds `copy.app_path` from `source`, leaving `source` untouched, signed with the identity kept in `signing`.
    fn make_copy(&self, source: &InstalledApp, copy: &AppCopy, signing: &Path) -> Result<()>;
    /// Whether macOS hands sign-in links to Twiins' helper.
    fn links_come_to_twiins(&self) -> Result<bool>;
    /// Hands sign-in links to Twiins' helper, or back to their own apps.
    fn route_links(&self, to_twiins: bool) -> Result<()>;
    /// Tells macOS about an app that appeared or changed, so its name and icon are read again.
    fn register_app(&self, app_path: &Path);
    /// Adds `copy` to the apps allowed to read the app's saved items under `service`, after showing `prompt`.
    fn share_keychain_items(&self, service: &str, copy: &InstalledApp, prompt: &KeychainPrompt) -> Result<()>;
    fn trash(&self, path: &Path) -> Result<()>;
    /// The system's first preferred language, such as "es-419".
    fn preferred_language(&self) -> String;
    fn home(&self) -> PathBuf;
}

pub struct MacOs;

impl MacOs {
    fn entries(folder: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(folder).map(|entries| entries.flatten().map(|e| e.path()).collect()).unwrap_or_default()
    }

    fn has_extension(path: &Path, extension: &str) -> bool {
        path.extension().and_then(|e| e.to_str()) == Some(extension)
    }

    fn read_app(path: &Path) -> Option<InstalledApp> {
        if !Self::has_extension(path, "app") {
            return None;
        }
        let info = plist::Value::from_file(path.join("Contents/Info.plist")).ok()?;
        let info = info.as_dictionary()?;
        let text = |key: &str| info.get(key).and_then(|v| v.as_string()).map(str::to_string);
        let executable = text("CFBundleExecutable")?;
        Some(InstalledApp {
            bundle_id: text("CFBundleIdentifier")?,
            name: text("CFBundleDisplayName")
                .or_else(|| text("CFBundleName"))
                .unwrap_or_else(|| path.file_stem().unwrap_or_default().to_string_lossy().into_owned()),
            path: path.to_path_buf(),
            executable: path.join("Contents/MacOS").join(executable),
            version: text("CFBundleShortVersionString"),
            electron: path.join("Contents/Frameworks/Electron Framework.framework").exists(),
        })
    }
}

impl System for MacOs {
    fn installed_apps(&self) -> Vec<InstalledApp> {
        let folders = [PathBuf::from("/Applications"), self.home().join("Applications")];
        let mut apps = Vec::new();
        for folder in folders {
            for path in Self::entries(&folder) {
                if Self::has_extension(&path, "localized") {
                    apps.extend(Self::entries(&path).iter().filter_map(|inner| Self::read_app(inner)));
                } else {
                    apps.extend(Self::read_app(&path));
                }
            }
        }
        apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        apps
    }

    fn processes(&self) -> Vec<Process> {
        let Ok(output) = Command::new("/bin/ps").args(["-axww", "-o", "pid=,command="]).output() else {
            return Vec::new();
        };
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| {
                let line = line.trim_start();
                let (pid, command) = line.split_once(' ')?;
                Some(Process { pid: pid.parse().ok()?, command: command.trim_start().to_string() })
            })
            .collect()
    }

    fn window_order(&self) -> Vec<i32> {
        macos_windows::owner_pids_front_to_back()
    }

    fn launch(&self, app: &InstalledApp, args: &[String], env: &BTreeMap<String, String>) -> Result<()> {
        let mut open = Command::new("/usr/bin/open");
        open.arg("-n").arg("-a").arg(&app.path);
        for (name, value) in env {
            open.arg("--env").arg(format!("{name}={value}"));
        }
        if !args.is_empty() {
            open.arg("--args").args(args);
        }
        let status = open.status().context("could not run the open command")?;
        if !status.success() {
            return Err(UserError::new("error_open_refused").with("app", &app.name).into());
        }
        Ok(())
    }

    fn quit(&self, pid: i32) {
        let _ = Command::new("/bin/kill").args(["-TERM", &pid.to_string()]).status();
    }

    fn copy_folder(&self, from: &Path, to: &Path) -> Result<()> {
        let status = Command::new("/bin/cp").arg("-Rc").arg(from).arg(to).status().context("could not run cp")?;
        if !status.success() {
            return Err(UserError::new("error_backup_failed").into());
        }
        Ok(())
    }

    fn make_copy(&self, source: &InstalledApp, copy: &AppCopy, signing: &Path) -> Result<()> {
        let failed = || UserError::new("error_copy_failed").with("app", &source.name);
        let icon_tool = helper_tool(ICON_TOOL).ok_or_else(failed)?;
        if let Some(parent) = copy.app_path.parent() {
            std::fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        }
        succeed(Command::new("/bin/cp").arg("-Rc").arg(&source.path).arg(&copy.app_path)).map_err(|_| failed())?;
        let (source_icon, executable) = rename_copy(&copy.app_path, copy).map_err(|_| failed())?;
        let resources = copy.app_path.join("Contents/Resources");
        succeed(Command::new(icon_tool).arg(resources.join(source_icon)).arg(resources.join(COPY_ICON)).arg(&copy.colour).arg(&copy.letter))
            .map_err(|_| failed())?;
        let binary = copy.app_path.join("Contents/MacOS").join(&executable);
        crate::signing::sign_as(&binary, &copy.bundle_id, signing).map_err(|_| failed())?;
        crate::signing::sign(&copy.app_path, signing).map_err(|_| failed())?;
        succeed(Command::new("/usr/bin/codesign").args(["--verify", "--strict"]).arg(&copy.app_path)).map_err(|_| failed())?;
        Ok(())
    }

    fn links_come_to_twiins(&self) -> Result<bool> {
        Ok(link_helper("--status")?.contains("handled by Twiins"))
    }

    fn route_links(&self, to_twiins: bool) -> Result<()> {
        link_helper(if to_twiins { "--register" } else { "--restore" }).map(|_| ())
    }

    fn register_app(&self, app_path: &Path) {
        let _ = Command::new(LSREGISTER).arg("-f").arg(app_path).output();
    }

    fn share_keychain_items(&self, service: &str, copy: &InstalledApp, prompt: &KeychainPrompt) -> Result<()> {
        let helper = helper_tool(LINK_HELPER).ok_or_else(|| UserError::new("error_helper_missing"))?;
        let output = Command::new(helper)
            .arg("--share-keychain")
            .arg(service)
            .arg(&copy.path)
            .args([&prompt.explanation, &prompt.proceed, &prompt.cancel])
            .output()
            .context("could not run the link helper")?;
        if !output.status.success() {
            return Err(UserError::new("error_keychain_refused").with("app", &copy.name).into());
        }
        Ok(())
    }

    fn trash(&self, path: &Path) -> Result<()> {
        let script = "function run(argv){ObjC.import('Foundation'); return $.NSFileManager.defaultManager.trashItemAtURLResultingItemURLError($.NSURL.fileURLWithPath(argv[0]), null, null)}";
        let output = Command::new("/usr/bin/osascript")
            .args(["-l", "JavaScript", "-e", script])
            .arg(path)
            .output()
            .context("could not run osascript")?;
        if String::from_utf8_lossy(&output.stdout).trim() != "true" {
            return Err(UserError::new("error_trash_failed").into());
        }
        Ok(())
    }

    fn bring_to_front(&self, pid: i32) -> Result<()> {
        let script = format!(
            "ObjC.import('AppKit'); $.NSRunningApplication.runningApplicationWithProcessIdentifier({pid}).activateWithOptions(3)"
        );
        let status = Command::new("/usr/bin/osascript")
            .args(["-l", "JavaScript", "-e", &script])
            .stdout(std::process::Stdio::null())
            .status()
            .context("could not run osascript")?;
        if !status.success() {
            return Err(UserError::new("error_front_failed").into());
        }
        Ok(())
    }

    fn preferred_language(&self) -> String {
        Command::new("/usr/bin/defaults")
            .args(["read", "-g", "AppleLanguages"])
            .output()
            .ok()
            .and_then(|output| String::from_utf8_lossy(&output.stdout).split('"').nth(1).map(str::to_string))
            .unwrap_or_default()
    }

    fn home(&self) -> PathBuf {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
    }
}

const COPY_ICON: &str = "twiins-icon.icns";
const LSREGISTER: &str = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";
/// Keys that would make a copy claim links, files or the original's icon. The name Electron uses to find its helpers stays.
const KEYS_A_COPY_DROPS: [&str; 5] =
    ["CFBundleIconName", "CFBundleURLTypes", "CFBundleDocumentTypes", "UTExportedTypeDeclarations", "UTImportedTypeDeclarations"];

fn succeed(command: &mut Command) -> Result<()> {
    let output = command.output().context("could not start a command")?;
    anyhow::ensure!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    Ok(())
}

/// Gives the copy its own identity and returns the file name of the icon it inherited.
/// Points the copy at a launcher that opens the app's own executable, returned with the original icon file.
fn rename_copy(app_path: &Path, copy: &AppCopy) -> Result<(String, String)> {
    let info_path = app_path.join("Contents/Info.plist");
    let mut info = plist::Value::from_file(&info_path)?;
    let info_dict = info.as_dictionary_mut().context("Info.plist is not a dictionary")?;
    let icon = info_dict.get("CFBundleIconFile").and_then(|v| v.as_string()).context("the app names no icon file")?;
    let icon = if icon.ends_with(".icns") { icon.to_string() } else { format!("{icon}.icns") };
    let executable = info_dict.get("CFBundleExecutable").and_then(|v| v.as_string()).context("the app names no executable")?.to_string();
    let launcher = app_path.join("Contents/MacOS").join(crate::app_copy::LAUNCHER);
    std::fs::write(&launcher, crate::app_copy::launcher(copy, &executable))?;
    std::fs::set_permissions(&launcher, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    info_dict.insert("CFBundleExecutable".into(), crate::app_copy::LAUNCHER.into());
    for key in KEYS_A_COPY_DROPS {
        info_dict.remove(key);
    }
    info_dict.insert("CFBundleIdentifier".into(), copy.bundle_id.clone().into());
    info_dict.insert("CFBundleDisplayName".into(), copy.display_name.clone().into());
    info_dict.insert("CFBundleIconFile".into(), COPY_ICON.into());
    info.to_file_xml(&info_path)?;
    Ok((icon, executable))
}

const ICON_TOOL: &str = "twiins-icon-badge";
const LINK_HELPER: &str = "twiins-link-helper";

fn helper_tool(name: &str) -> Option<PathBuf> {
    const HELPER: &str = "Twiins Link Helper.app/Contents/MacOS";
    let own_folder = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf));
    let beside_me = own_folder.clone().map(|folder| folder.join(name));
    let in_bundled_helper = own_folder.map(|folder| folder.join("../Resources").join(HELPER).join(name));
    let development = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../helper/build").join(HELPER).join(name);
    beside_me.into_iter().chain(in_bundled_helper).chain([development]).find(|path| path.is_file())
}

fn link_helper(argument: &str) -> Result<String> {
    let helper = helper_tool(LINK_HELPER).ok_or_else(|| UserError::new("error_helper_missing"))?;
    let output = Command::new(helper).arg(argument).output().context("could not run the link helper")?;
    if !output.status.success() {
        return Err(UserError::new("error_links_refused").into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(target_os = "macos")]
mod macos_windows {
    use core_foundation::array::CFArray;
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::number::CFNumber;
    use core_foundation::string::CFString;
    use core_graphics::window::{
        copy_window_info, kCGNullWindowID, kCGWindowLayer, kCGWindowListExcludeDesktopElements,
        kCGWindowListOptionOnScreenOnly, kCGWindowOwnerPID,
    };

    pub fn owner_pids_front_to_back() -> Vec<i32> {
        let options = kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements;
        let Some(windows) = copy_window_info(options, kCGNullWindowID) else { return Vec::new() };
        let windows: CFArray<CFDictionary<CFString, CFType>> =
            unsafe { CFArray::wrap_under_get_rule(windows.as_concrete_TypeRef()) };
        let pid_key = unsafe { CFString::wrap_under_get_rule(kCGWindowOwnerPID) };
        let layer_key = unsafe { CFString::wrap_under_get_rule(kCGWindowLayer) };
        let number = |window: &CFDictionary<CFString, CFType>, key: &CFString| {
            window.find(key).and_then(|value| value.downcast::<CFNumber>()).and_then(|n| n.to_i64())
        };
        let mut pids = Vec::new();
        for window in windows.iter() {
            if number(&window, &layer_key) != Some(0) {
                continue;
            }
            if let Some(pid) = number(&window, &pid_key) {
                let pid = pid as i32;
                if !pids.contains(&pid) {
                    pids.push(pid);
                }
            }
        }
        pids
    }
}

#[cfg(not(target_os = "macos"))]
mod macos_windows {
    pub fn owner_pids_front_to_back() -> Vec<i32> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "builds a real copy of Claude; run by hand on a Mac with Claude installed"]
    fn a_real_copy_is_signed_with_the_twiins_certificate() {
        let root = std::env::temp_dir().join(format!("twiins-real-copy-{}", std::process::id()));
        let source = MacOs.installed_apps().into_iter().find(|app| app.bundle_id == "com.anthropic.claudefordesktop").unwrap();
        let copy = AppCopy {
            app_path: root.join("apps/check/Claude Check.app"),
            bundle_id: "dev.twiins.copy.claude.check".into(),
            display_name: "Claude Check".into(),
            colour: "purple".into(),
            letter: "C".into(),
            source_version: source.version.clone(),
            layout: 2,
            launch_args: vec![format!("--user-data-dir={}", root.join("data").display())],
            launch_env: [("CLAUDE_CONFIG_DIR".to_string(), root.join("config").to_string_lossy().into_owned())].into(),
        };
        let searched_before = Command::new("/usr/bin/security").args(["list-keychains", "-d", "user"]).output().unwrap().stdout;

        MacOs.make_copy(&source, &copy, &root.join("signing")).unwrap();

        let requirement = Command::new("/usr/bin/codesign").args(["-d", "-r-"]).arg(&copy.app_path).output().unwrap();
        let requirement = String::from_utf8_lossy(&requirement.stdout);
        assert!(requirement.contains("identifier \"dev.twiins.copy.claude.check\" and certificate leaf = H\""), "{requirement}");
        let launcher = std::fs::read_to_string(copy.app_path.join("Contents/MacOS").join(crate::app_copy::LAUNCHER)).unwrap();
        assert!(launcher.contains("--user-data-dir=") && launcher.contains("CLAUDE_CONFIG_DIR="), "{launcher}");
        let app_binary = Command::new("/usr/bin/codesign").args(["-d", "-r-"]).arg(copy.app_path.join("Contents/MacOS/Claude")).output().unwrap();
        assert!(String::from_utf8_lossy(&app_binary.stdout).contains("dev.twiins.copy.claude.check"), "the app's binary runs under the copy's name");
        let helper = copy.app_path.join("Contents/Frameworks/Claude Helper.app");
        let helper_signer = Command::new("/usr/bin/codesign").args(["-dv"]).arg(&helper).output().unwrap();
        assert!(String::from_utf8_lossy(&helper_signer.stderr).contains("TeamIdentifier=Q6L2SF6YDW"), "helpers keep Anthropic's signature");
        assert!(Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(&copy.app_path).status().unwrap().success());
        let searched_after = Command::new("/usr/bin/security").args(["list-keychains", "-d", "user"]).output().unwrap().stdout;
        assert_eq!(searched_before, searched_after);
        std::fs::remove_dir_all(root).unwrap();
    }
}
