//! Turns an installed app's own icon into something the window can show.
use base64::Engine;
use std::process::Command;
use twiins_core::SupportedApp;

pub fn data_url(app: &SupportedApp) -> Option<String> {
    let bundle = app.path.as_ref()?;
    let cached = std::env::temp_dir().join("twiins-icons").join(format!("{}.png", app.recipe_id));
    if !cached.is_file() {
        let info = plist::Value::from_file(bundle.join("Contents/Info.plist")).ok()?;
        let name = info.as_dictionary()?.get("CFBundleIconFile")?.as_string()?.to_string();
        let name = if name.ends_with(".icns") { name } else { format!("{name}.icns") };
        std::fs::create_dir_all(cached.parent()?).ok()?;
        let converted = Command::new("/usr/bin/sips")
            .args(["-s", "format", "png", "-Z", "128"])
            .arg(bundle.join("Contents/Resources").join(name))
            .arg("--out")
            .arg(&cached)
            .output()
            .ok()?;
        if !converted.status.success() {
            return None;
        }
    }
    let png = std::fs::read(&cached).ok()?;
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
}
