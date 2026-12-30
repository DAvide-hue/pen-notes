//! Is there a newer Pen Notes? Once a day the app asks GitHub for the number of the latest version,
//! unless that is switched off in Settings. The request says nothing about the person, the device or
//! the notebooks, not even which version is asking. Nothing is downloaded: the person gets the new
//! version from the release page.

use std::sync::{Arc, Mutex};
use std::time::Duration;

const LATEST: &str = "https://api.github.com/repos/DAvide-hue/pen-notes/releases/latest";
/// The page of the latest version. Always this address, never one read from the answer.
pub const PAGE: &str = "https://github.com/DAvide-hue/pen-notes/releases/latest";

const HOUR: i64 = 60 * 60 * 1000;
/// Between one look and the next.
pub const EVERY: i64 = 24 * HOUR;
/// After one that failed (no connection).
pub const RETRY: i64 = HOUR;

/// This version of the app.
pub const THIS: &str = env!("CARGO_PKG_VERSION");

/// "v2.1.0" or "2.1.0", and nothing else.
fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.strip_prefix('v').unwrap_or(version).split('.').map(|p| {
        let digits = !p.is_empty() && p.len() <= 6 && p.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| p.parse().ok()).flatten()
    });
    let v = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(v)
}

/// Whether `version` came out after `than`. What isn't a version number never did.
pub fn is_newer(version: &str, than: &str) -> bool {
    matches!((numbers(version), numbers(than)), (Some(a), Some(b)) if a > b)
}

/// The version in GitHub's answer, as "2.1.0".
fn version_in(answer: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(answer).ok()?;
    let [a, b, c] = numbers(v.get("tag_name")?.as_str()?)?;
    Some(format!("{a}.{b}.{c}"))
}

/// Whether it's time to look again, `last` being when that was last done (0: never). A clock that
/// was put back doesn't stop it.
pub fn is_due(last: i64, now: i64) -> bool {
    last > now || now - last >= EVERY
}

fn ask() -> Option<String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).build().into();
    // (GitHub refuses requests with no User-Agent.)
    let mut r = agent.get(LATEST).header("User-Agent", "Pen-Notes").header("Accept", "application/vnd.github+json").call().ok()?;
    version_in(&r.body_mut().with_config().limit(1024 * 1024).read_to_string().ok()?)
}

#[derive(Default)]
struct Shared {
    busy: bool,
    answer: Option<Option<String>>,
}

/// The question to GitHub, asked in the background.
#[derive(Default)]
pub struct Updates(Arc<Mutex<Shared>>);

impl Updates {
    /// Asks; `done` is called when there is an answer.
    pub fn start(&self, done: impl FnOnce() + Send + 'static) {
        let shared = self.0.clone();
        {
            let Ok(mut s) = shared.lock() else { return };
            if s.busy {
                return;
            }
            s.busy = true;
        }
        std::thread::spawn(move || {
            let answer = ask();
            if let Ok(mut s) = shared.lock() {
                s.busy = false;
                s.answer = Some(answer);
            }
            done();
        });
    }

    /// The answer, once: the latest version, or None inside when GitHub couldn't be asked.
    pub fn take(&self) -> Option<Option<String>> {
        self.0.lock().ok()?.answer.take()
    }

    #[cfg(test)]
    pub fn answered(answer: Option<&str>) -> Updates {
        Updates(Arc::new(Mutex::new(Shared { busy: false, answer: Some(answer.map(str::to_owned)) })))
    }
}

/// The page to say what you think of the app. It tells the version and the system, in boxes the
/// person sees and can change before sending anything.
pub fn feedback_page() -> String {
    let system = match std::env::consts::OS {
        "android" => "Android",
        "macos" => "Mac",
        "windows" => "Windows",
        _ => "Linux",
    };
    format!("https://github.com/DAvide-hue/pen-notes/issues/new?template=feedback.yml&version={THIS}&system={system}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_goes_by_the_numbers() {
        assert!(is_newer("2.1.0", "2.0.0"));
        assert!(is_newer("v2.0.10", "2.0.9"));
        assert!(is_newer("10.0.0", "9.9.9"));
        assert!(!is_newer("2.0.0", "2.0.0"));
        assert!(!is_newer("1.9.9", "2.0.0"));
        for odd in ["", "v", "3", "3.0", "3.0.0.1", "3.0.0-beta", "3.0.x", "+3.0.0", "3.0.99999999999"] {
            assert!(!is_newer(odd, "2.0.0"), "{odd}");
        }
        assert!(numbers(THIS).is_some(), "the app's own version can be compared");
    }

    #[test]
    fn only_the_number_is_taken_from_the_answer() {
        assert_eq!(version_in(r#"{"tag_name":"v2.1.0","html_url":"https://elsewhere.example"}"#).as_deref(), Some("2.1.0"));
        for odd in ["", "[]", r#"{"message":"Not Found"}"#, r#"{"tag_name":3}"#, r#"{"tag_name":"v2.1.0 <b>now</b>"}"#] {
            assert_eq!(version_in(odd), None, "{odd}");
        }
    }

    #[test]
    fn once_a_day() {
        let now = 1_800_000_000_000;
        assert!(is_due(0, now));
        assert!(!is_due(now - EVERY + 1, now));
        assert!(is_due(now - EVERY, now));
        assert!(is_due(now + HOUR, now), "the clock was put back");
    }

    /// Asks GitHub for real: cargo test --lib asks_github -- --ignored
    #[test]
    #[ignore]
    fn asks_github() {
        let v = ask().expect("no answer from GitHub");
        assert!(numbers(&v).is_some(), "{v}");
        println!("latest: {v}");
    }
}
