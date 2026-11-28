//! A watchdog for a window that stops answering ("not responding"): each part of a frame says when
//! it starts (`at`), and a thread of its own prints any part the window has been in for longer than
//! `HUNG`, and how long it took in the end, so a hang played by hand names where it was.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Longer than this in one part of a frame is printed.
const HUNG: Duration = Duration::from_secs(1);

static NOW: Mutex<Option<(&'static str, Instant)>> = Mutex::new(None);

/// The window is now in `stage`.
pub fn at(stage: &'static str) {
    if let Ok(mut now) = NOW.lock() {
        *now = Some((stage, Instant::now()));
    }
}

/// Starts the watchdog.
pub fn watch() {
    std::thread::Builder::new()
        .name("hang watchdog".into())
        .spawn(|| {
            let mut told: Option<(&'static str, Instant)> = None;
            loop {
                std::thread::sleep(Duration::from_millis(200));
                let Some((stage, since)) = NOW.lock().ok().and_then(|n| *n) else { continue };
                match told {
                    Some((s, t)) if s == stage && t == since => {}
                    Some((s, t)) => {
                        eprintln!("the window was busy {:.1} s in {s}", since.saturating_duration_since(t).as_secs_f32());
                        told = None;
                    }
                    None if since.elapsed() > HUNG => {
                        eprintln!("the window has been busy {:.1} s in {stage}…", since.elapsed().as_secs_f32());
                        told = Some((stage, since));
                    }
                    None => {}
                }
            }
        })
        .expect("a watchdog thread");
}
