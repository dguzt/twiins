//! The profiles window.
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

const PROFILES_WINDOW: &str = "profiles";

pub fn show_profiles(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(PROFILES_WINDOW) {
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    let window = WebviewWindowBuilder::new(app, PROFILES_WINDOW, WebviewUrl::App("index.html".into()))
        .title("Twiins")
        .inner_size(440.0, 680.0)
        .min_inner_size(380.0, 420.0)
        .resizable(true);
    #[cfg(target_os = "macos")]
    let window = window.title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true);
    let _ = window.build();
}
