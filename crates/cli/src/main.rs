use anyhow::{anyhow, bail, Context, Result};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::Command;
use twiins_core::system::MacOs;
use twiins_core::{NewProfile, Twiins};

const HELPER_APP: &str = "Twiins Link Helper.app";
const HELPER_BINARY: &str = "Contents/MacOS/twiins-link-helper";

#[derive(Parser)]
#[command(name = "twiins", version, about = "Run several copies of one desktop app, each with its own account")]
struct Cli {
    /// Print machine-readable JSON
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Supported apps and whether each is installed
    Apps,
    /// List profiles
    List,
    /// Create a profile with its own folders
    Add {
        name: String,
        #[arg(long, default_value = "claude")]
        app: String,
        #[arg(long, default_value = "orange")]
        colour: String,
        /// Use a data folder that already exists instead of creating one
        #[arg(long)]
        data_dir: Option<PathBuf>,
        /// Use a config folder that already exists instead of creating one
        #[arg(long)]
        config_dir: Option<PathBuf>,
    },
    /// Keep the app's current install as a profile, in place
    Adopt {
        name: String,
        #[arg(long, default_value = "claude")]
        app: String,
        #[arg(long, default_value = "blue")]
        colour: String,
    },
    /// Remove a profile from the list. Its folders and sessions stay
    Remove { id: String },
    /// Removed profiles whose folders are still on your Mac
    Space,
    /// Put a removed profile back, with its folders and sessions
    Restore { id: String },
    /// Move a removed profile's folders, and its sessions, to the Trash
    Free {
        id: String,
        /// Skip the question
        #[arg(long)]
        yes: bool,
    },
    /// Rename a profile or change its colour
    Edit {
        id: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        colour: String,
    },
    /// Open a profile, or bring it to the front if it is running
    Open { id: String },
    /// Check that every profile can open
    Health,
    /// Candidate profiles for an incoming link
    Route {
        #[arg(long)]
        scheme: String,
    },
    /// Link handling
    Links {
        #[command(subcommand)]
        action: LinksCmd,
    },
}

#[derive(Subcommand)]
enum LinksCmd {
    /// Let Twiins receive app links and send them to the right profile
    Claim,
    /// Hand link handling back to the apps
    Release,
    /// Show whether Twiins is handling links
    Status,
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.0)
}

fn helper_binary() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("TWIINS_LINK_HELPER") {
        return Ok(PathBuf::from(path));
    }
    let exe = std::env::current_exe()?.canonicalize()?;
    let dir = exe.parent().ok_or_else(|| anyhow!("no folder for the twiins binary"))?;
    let beside_tool = dir.join("twiins-link-helper");
    if beside_tool.is_file() {
        return Ok(beside_tool);
    }
    let candidates = [
        dir.join(HELPER_APP),
        dir.join("../Helpers").join(HELPER_APP),
        dir.join("../Resources").join(HELPER_APP),
        dir.join("../../helper/build").join(HELPER_APP),
    ];
    candidates
        .iter()
        .map(|app| app.join(HELPER_BINARY))
        .find(|binary| binary.is_file())
        .ok_or_else(|| anyhow!("The Twiins link helper was not found next to the twiins tool"))
}

fn run_helper(argument: &str) -> Result<String> {
    let output = Command::new(helper_binary()?).arg(argument).output().context("running the link helper")?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !output.status.success() {
        bail!("{}", if text.is_empty() { "The link helper failed".to_string() } else { text });
    }
    Ok(text)
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let twiins = Twiins::new(MacOs);
    match cli.command {
        Cmd::Apps => {
            let apps = twiins.supported_apps()?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&apps)?);
            } else {
                for app in apps {
                    let state = if app.installed { "installed" } else { "not installed" };
                    println!("{:<10} {:<14} {:<16} {}", app.recipe_id, state, format!("{:?}", app.availability), app.note.unwrap_or_default());
                }
            }
        }
        Cmd::List => {
            let profiles = twiins.profiles()?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&profiles)?);
            } else if profiles.is_empty() {
                println!("No profiles yet. Try: twiins adopt Work");
            } else {
                for status in profiles {
                    let state = match status.pid {
                        Some(pid) => format!("running (pid {pid})"),
                        None => "not running".to_string(),
                    };
                    let kind = if status.profile.adopted { " [current install]" } else { "" };
                    println!(
                        "{:<14} {:<10} {:<8} {}{}",
                        status.profile.id, status.app_name, status.profile.colour, state, kind
                    );
                }
            }
        }
        Cmd::Add { name, app, colour, data_dir, config_dir } => {
            let profile = twiins.add_profile(NewProfile {
                app: &app,
                name: &name,
                colour: &colour,
                existing_data_dir: data_dir,
                existing_config_dir: config_dir,
            })?;
            println!("Created profile '{}' ({})", profile.name, profile.id);
        }
        Cmd::Adopt { name, app, colour } => {
            let profile = twiins.adopt(&app, &name, &colour)?;
            println!("Kept the current install as profile '{}' ({})", profile.name, profile.id);
        }
        Cmd::Remove { id } => {
            let profile = twiins.remove_profile(&id)?;
            println!("Removed profile '{}'. Its folders and sessions stay; see: twiins space", profile.name);
        }
        Cmd::Space => {
            let left = twiins.space()?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&left)?);
            } else if left.is_empty() {
                println!("Nothing to free. No removed profile has folders left.");
            } else {
                for item in left {
                    println!("{:<14} {:<14} {:>9}  {} sessions", item.id, item.name, megabytes(item.bytes), item.sessions);
                }
            }
        }
        Cmd::Restore { id } => {
            let profile = twiins.restore_removed(&id)?;
            println!("'{}' is back, with its folders and sessions", profile.name);
        }
        Cmd::Free { id, yes } => {
            let item = twiins.space()?.into_iter().find(|item| item.id == id).ok_or_else(|| anyhow!("no removed profile called '{id}'. See: twiins space"))?;
            if !yes {
                print!("Move {}'s folders ({}) and its {} sessions to the Trash? Emptying the Trash loses them for good. [y/N] ", item.name, megabytes(item.bytes), item.sessions);
                std::io::Write::flush(&mut std::io::stdout())?;
                let mut answer = String::new();
                std::io::stdin().read_line(&mut answer)?;
                if !matches!(answer.trim(), "y" | "Y" | "yes") {
                    println!("Nothing was moved.");
                    return Ok(());
                }
            }
            twiins.free_space(&id)?;
            println!("{}'s folders are in the Trash. Put them back from there to keep the sessions.", item.name);
        }
        Cmd::Open { id } => {
            let profile = twiins.open(&id)?;
            if twiins.links_claimed()? {
                let _ = run_helper("--register");
            }
            println!("Opened '{}'", profile.name);
        }
        Cmd::Edit { id, name, colour } => {
            twiins.edit_profile(&id, &name, &colour)?;
            println!("Saved '{name}'");
        }
        Cmd::Health => {
            let problems = twiins.health()?;
            if problems.is_empty() {
                println!("Everything looks fine. Every profile can open.");
            }
            problems.iter().for_each(|problem| println!("{problem}"));
        }
        Cmd::Route { scheme } => {
            println!("{}", serde_json::to_string_pretty(&twiins.route(&scheme)?)?);
        }
        Cmd::Links { action } => match action {
            LinksCmd::Claim => {
                println!("{}", run_helper("--register")?);
                twiins.set_links_claimed(true)?;
            }
            LinksCmd::Release => {
                println!("{}", run_helper("--restore")?);
                twiins.set_links_claimed(false)?;
            }
            LinksCmd::Status => println!("{}", run_helper("--status")?),
        },
    }
    Ok(())
}
