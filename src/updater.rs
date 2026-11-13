//! Automatic update checks against the GitHub releases of dawnsalazar/burrow.
//!
//! Burrow asks GitHub for the latest release now and then. If a release is newer than this build
//! and has a Burrow.exe attached, the app offers it. Installing swaps the exe in place (Windows
//! lets a running exe be renamed) and restarts Burrow.

use serde_json::{json, Value};
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::Mutex;

use crate::sys;

pub const REPO: &str = "dawnsalazar/burrow";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Default)]
struct UpdateState {
    checking: bool,
    checked: bool,
    latest: Option<String>,
    url: Option<String>,
    notes: Option<String>,
    error: Option<String>,
    installing: bool,
}

static STATE: Mutex<UpdateState> = Mutex::new(UpdateState {
    checking: false,
    checked: false,
    latest: None,
    url: None,
    notes: None,
    error: None,
    installing: false,
});

fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let mut it = v.trim().trim_start_matches(['v', 'V']).split(['.', '-', '+']).map(|p| p.parse::<u64>());
    Some((it.next()?.ok()?, it.next().and_then(Result::ok).unwrap_or(0), it.next().and_then(Result::ok).unwrap_or(0)))
}

fn newer(candidate: &str, current: &str) -> bool {
    matches!((parse_version(candidate), parse_version(current)), (Some(a), Some(b)) if a > b)
}

/// GET without -f, so GitHub's "Not Found" (no releases yet) comes back as JSON, not an error.
fn curl(args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new("curl.exe")
        .args(["-sSL", "--max-time", "60", "-H", "User-Agent: Burrow-updater"])
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}

/// Asks GitHub for the latest release. Quiet: failures only show up in the snapshot.
pub fn check() {
    {
        let mut s = STATE.lock().unwrap();
        if s.checking || s.installing {
            return;
        }
        s.checking = true;
        s.error = None;
    }
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let result = curl(&["-H", "Accept: application/vnd.github+json", &url]);
    let mut s = STATE.lock().unwrap();
    s.checking = false;
    s.checked = true;
    let Some(body) = result else {
        // No releases yet (404) or offline: nothing to offer.
        s.error = Some("Couldn't reach GitHub to check for updates.".into());
        return;
    };
    let Ok(rel) = serde_json::from_slice::<Value>(&body) else {
        s.error = Some("GitHub sent an unexpected reply. Burrow will try again later.".into());
        return;
    };
    let tag = rel["tag_name"].as_str().unwrap_or("").to_string();
    let asset = rel["assets"].as_array().and_then(|a| {
        a.iter().find(|x| x["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case("Burrow.exe")))
    });
    let dl = asset.and_then(|a| a["browser_download_url"].as_str()).map(str::to_string);
    if newer(&tag, VERSION) && dl.is_some() {
        s.latest = Some(tag.trim_start_matches(['v', 'V']).to_string());
        s.url = dl;
        s.notes = rel["body"].as_str().map(|b| b.chars().take(600).collect());
    } else {
        s.latest = None;
        s.url = None;
        s.notes = None;
    }
}

pub fn snapshot() -> Value {
    let s = STATE.lock().unwrap().clone();
    json!({
        "current": VERSION,
        "checking": s.checking,
        "checked": s.checked,
        "available": s.latest,
        "notes": s.notes,
        "error": s.error,
        "installing": s.installing,
    })
}

/// Downloads the new Burrow.exe, swaps it in and starts it. On success the caller should quit.
pub fn install() -> Result<(), String> {
    let url = {
        let mut s = STATE.lock().unwrap();
        let Some(url) = s.url.clone() else { return Err("There's no update to install.".into()) };
        s.installing = true;
        url
    };
    let result = (|| {
        // Only ever take files from this project's own GitHub releases.
        if !url.starts_with(&format!("https://github.com/{REPO}/releases/download/")) {
            return Err("That update didn't come from Burrow's GitHub page, so it was skipped.".to_string());
        }
        let exe = sys::exe_path();
        let new = exe.with_extension("new");
        let old = exe.with_extension("old");
        let _ = std::fs::remove_file(&new);
        let ok = Command::new("curl.exe")
            .args(["-sSfL", "--max-time", "300", "-H", "User-Agent: Burrow-updater", "-o"])
            .arg(&new)
            .arg(&url)
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        let bytes = std::fs::read(&new).unwrap_or_default();
        if !ok || bytes.len() < 100_000 || !bytes.starts_with(b"MZ") {
            let _ = std::fs::remove_file(&new);
            return Err("The update didn't download properly. Try again later.".to_string());
        }
        let _ = std::fs::remove_file(&old);
        std::fs::rename(&exe, &old).map_err(|_| "Burrow couldn't replace itself. Is it in a protected folder?".to_string())?;
        if std::fs::rename(&new, &exe).is_err() {
            let _ = std::fs::rename(&old, &exe);
            return Err("Burrow couldn't replace itself. Is it in a protected folder?".to_string());
        }
        Command::new(&exe).arg("--updated").spawn().map_err(|_| "Updated, but couldn't restart. Open Burrow again.".to_string())?;
        Ok(())
    })();
    if result.is_err() {
        STATE.lock().unwrap().installing = false;
    }
    result
}

/// Leftover from the previous version after an update.
pub fn cleanup() {
    let _ = std::fs::remove_file(sys::exe_path().with_extension("old"));
}
