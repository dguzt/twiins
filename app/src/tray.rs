//! The menu bar item: one row per profile plus a few app-wide actions.
use crate::actions::{self, twiins};
use crate::{commands, update, window};
use std::sync::Mutex;
use std::time::Duration;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{App, AppHandle, Manager, Wry};
use twiins_core::i18n::Texts;
use twiins_core::{colour_dot, ProfileStatus};

const TRAY_ID: &str = "twiins";
const OPEN_PREFIX: &str = "open:";
const FRONT_CHECK_EVERY: Duration = Duration::from_secs(1);
const FULL_REFRESH_EVERY_CHECKS: u32 = 5;

#[derive(Default)]
pub struct LastMenu(Mutex<String>);

struct MenuContent {
    profiles: Vec<ProfileStatus>,
    links_on: bool,
    texts: Texts,
    front_pid: Option<i32>,
    update: Option<String>,
}

impl MenuContent {
    fn current(app: &AppHandle) -> Self {
        MenuContent {
            profiles: twiins().profiles().unwrap_or_default(),
            links_on: twiins().links_come_to_twiins().unwrap_or(false),
            texts: twiins().texts().unwrap_or_default(),
            front_pid: twiins().front_window_pid(),
            update: update::available_version(app),
        }
    }

    fn text<'a>(&'a self, key: &'a str) -> &'a str {
        self.texts.get(key).map(String::as_str).unwrap_or(key)
    }

    fn front_profile_label(&self) -> Option<String> {
        let front = self.profiles.iter().find(|p| p.pid.is_some() && p.pid == self.front_pid)?;
        Some(format!("{} {}", colour_dot(&front.profile.colour), front.profile.name))
    }

    fn fingerprint(&self) -> String {
        let rows: Vec<String> = self
            .profiles
            .iter()
            .map(|p| format!("{}|{}|{}|{}|{}", p.profile.id, p.profile.name, p.profile.colour, p.pid.is_some(), p.needs_reopen))
            .collect();
        format!("{}#{}#{}#{:?}#{:?}", rows.join(","), self.links_on, self.text("tray_quit"), self.front_profile_label(), self.update)
    }

    fn build(&self, app: &AppHandle) -> tauri::Result<Menu<Wry>> {
        let menu = Menu::new(app)?;
        if self.profiles.is_empty() {
            menu.append(&MenuItem::with_id(app, "none", self.text("tray_no_profiles"), false, None::<&str>)?)?;
        }
        for status in &self.profiles {
            let state = match (status.needs_reopen, status.pid) {
                (true, _) => format!("   — {}", self.text("tray_reopen_suffix")),
                (false, Some(_)) => format!("   — {}", self.text("tray_open_suffix")),
                (false, None) => String::new(),
            };
            let label = format!("{} {} ({}){}", colour_dot(&status.profile.colour), status.profile.name, status.app_name, state);
            let id = format!("{OPEN_PREFIX}{}", status.profile.id);
            menu.append(&MenuItem::with_id(app, id, label, true, None::<&str>)?)?;
        }
        menu.append(&PredefinedMenuItem::separator(app)?)?;
        menu.append(&MenuItem::with_id(app, "manage", self.text("tray_profiles"), true, None::<&str>)?)?;
        menu.append(&CheckMenuItem::with_id(app, "links", self.text("routing_title"), true, self.links_on, None::<&str>)?)?;
        menu.append(&PredefinedMenuItem::separator(app)?)?;
        if let Some(version) = &self.update {
            let label = twiins_core::i18n::fill(self.text("tray_update"), "version", version);
            menu.append(&MenuItem::with_id(app, "update", label, true, None::<&str>)?)?;
        }
        menu.append(&MenuItem::with_id(app, "quit", self.text("tray_quit"), true, None::<&str>)?)?;
        Ok(menu)
    }
}

/// Reads the current state on the calling thread, which must not be the main one, and draws on the main thread.
pub fn refresh(app: &AppHandle) {
    let content = MenuContent::current(app);
    let for_main_thread = app.clone();
    let _ = app.run_on_main_thread(move || show(&for_main_thread, &content));
}

fn show(app: &AppHandle, content: &MenuContent) {
    let fingerprint = content.fingerprint();
    let last = app.state::<LastMenu>();
    let mut last = last.0.lock().unwrap();
    if *last == fingerprint {
        return;
    }
    if let (Some(tray), Ok(menu)) = (app.tray_by_id(TRAY_ID), content.build(app)) {
        let _ = tray.set_title(content.front_profile_label());
        if tray.set_menu(Some(menu)).is_ok() {
            *last = fingerprint;
        }
    }
}

fn handle_click(app: &AppHandle, id: &str) {
    match id {
        "quit" => app.exit(0),
        "manage" => window::show_profiles(app),
        "update" => update::install(app),
        _ => {
            let (app, id) = (app.clone(), id.to_string());
            std::thread::spawn(move || {
                if let Err(problem) = change_from_menu(&app, &id) {
                    commands::show_problem(&app, problem);
                }
                refresh(&app);
            });
        }
    }
}

fn change_from_menu(app: &AppHandle, id: &str) -> anyhow::Result<()> {
    match id.strip_prefix(OPEN_PREFIX) {
        Some(profile_id) => actions::open_profile(profile_id),
        None => actions::set_link_handling(app, !twiins().links_come_to_twiins()?),
    }
}

pub fn install(app: &App) -> tauri::Result<()> {
    let handle = app.handle();
    let content = MenuContent::current(handle);
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png"))?)
        .icon_as_template(true)
        .tooltip("Twiins")
        .menu(&content.build(handle)?)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| handle_click(app, event.id().as_ref()))
        .build(app)?;
    Ok(())
}

pub fn keep_fresh(handle: AppHandle) {
    std::thread::spawn(move || {
        let mut last_front: Option<i32> = None;
        for check in 0u32.. {
            std::thread::sleep(FRONT_CHECK_EVERY);
            let front = twiins().front_window_pid();
            if front == last_front && check % FULL_REFRESH_EVERY_CHECKS != 0 {
                continue;
            }
            last_front = front;
            refresh(&handle);
        }
    });
}
