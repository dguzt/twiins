//! Background care: copies stay up to date and sign-in links keep coming to the right place.
use crate::actions::twiins;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use twiins_core::links::LinkWatch;

const CHECK_EVERY: Duration = Duration::from_secs(5);
const RETRY_FAILED_REPAIR_AFTER: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
pub struct Links(pub Mutex<LinkWatch>);

pub fn watch(app: AppHandle) {
    std::thread::spawn(move || {
        let mut failed_at: Option<Instant> = None;
        loop {
            if let Err(problem) = twiins().keep_links(&mut app.state::<Links>().0.lock().unwrap()) {
                eprintln!("Twiins could not check the sign-in links: {problem:#}");
            }
            if failed_at.is_none_or(|at| at.elapsed() > RETRY_FAILED_REPAIR_AFTER) {
                failed_at = twiins().repair_copies().err().map(|problem| {
                    eprintln!("Twiins could not update an app copy: {problem:#}");
                    Instant::now()
                });
            }
            std::thread::sleep(CHECK_EVERY);
        }
    });
}
