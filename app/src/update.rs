//! Finds newer releases and installs them when the person asks from the menu bar.
use crate::tray;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::UpdaterExt;

const FIRST_CHECK_AFTER: Duration = Duration::from_secs(30);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Default)]
pub struct Available(Mutex<Option<String>>);

pub fn available_version(app: &AppHandle) -> Option<String> {
    app.state::<Available>().0.lock().unwrap().clone()
}

async fn newer_version(app: &AppHandle) -> Option<String> {
    let update = app.updater().ok()?.check().await.ok()??;
    Some(update.version)
}

pub fn watch(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_CHECK_AFTER);
        loop {
            let found = tauri::async_runtime::block_on(newer_version(&app));
            *app.state::<Available>().0.lock().unwrap() = found;
            tray::refresh(&app);
            std::thread::sleep(CHECK_EVERY);
        }
    });
}

pub fn install(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let installed = async {
            let update = app.updater().ok()?.check().await.ok()??;
            update.download_and_install(|_, _| {}, || {}).await.ok()
        }
        .await;
        match installed {
            Some(()) => app.restart(),
            None => crate::commands::open_releases(),
        }
    });
}
