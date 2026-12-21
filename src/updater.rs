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

/// Public half of the release signing key (the private half never leaves the publisher's PC).
/// Every update must carry a Burrow.exe.sig made with it, or Burrow refuses to install it.
const RELEASE_KEY: &str = "14e5293dbe7303f7b259ee78cff26deefba40d0b21cbdadd0b13454e61bdd197";

pub const REPO: &str = "dawnsalazar/burrow";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Default)]
struct UpdateState {
    checking: bool,
    checked: bool,
    latest: Option<String>,
    url: Option<String>,
    sig_url: Option<String>,
    notes: Option<String>,
    error: Option<String>,
    installing: bool,
}

static STATE: Mutex<UpdateState> = Mutex::new(UpdateState {
    checking: false,
    checked: false,
    latest: None,
    url: None,
    sig_url: None,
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
    let asset_url = |name: &str| {
        rel["assets"].as_array().and_then(|a| {
            a.iter().find(|x| x["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))
        })
        .and_then(|a| a["browser_download_url"].as_str())
        .map(str::to_string)
    };
    let dl = asset_url("Burrow.exe");
    let sig = asset_url("Burrow.exe.sig");
    // Unsigned releases are never offered.
    if newer(&tag, VERSION) && dl.is_some() && sig.is_some() {
        s.latest = Some(tag.trim_start_matches(['v', 'V']).to_string());
        s.url = dl;
        s.sig_url = sig;
        s.notes = rel["body"].as_str().map(|b| b.chars().take(600).collect());
    } else {
        s.latest = None;
        s.url = None;
        s.sig_url = None;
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
    let (url, sig_url, version) = {
        let mut s = STATE.lock().unwrap();
        let (Some(url), Some(sig_url), Some(version)) = (s.url.clone(), s.sig_url.clone(), s.latest.clone()) else {
            return Err("There's no update to install.".into());
        };
        s.installing = true;
        (url, sig_url, version)
    };
    let result = (|| {
        // Only ever take files from this project's own GitHub releases.
        let ours = format!("https://github.com/{REPO}/releases/download/");
        if !url.starts_with(&ours) || !sig_url.starts_with(&ours) {
            return Err("That update didn't come from Burrow's GitHub page, so it was skipped.".to_string());
        }
        let sig = curl(&["-f", &sig_url]).unwrap_or_default();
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
        if !signed_by_burrow(&version, &bytes, &sig) {
            let _ = std::fs::remove_file(&new);
            return Err("This update isn't signed by Burrow, so it was skipped.".to_string());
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

fn unhex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if s.len() % 2 != 0 || !s.is_ascii() {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

/// Checks the release signature (made by src/bin/burrow-sign.rs) over the version and the exe.
fn signed_by_burrow(version: &str, exe: &[u8], sig_hex: &[u8]) -> bool {
    signed_with(RELEASE_KEY, version, exe, sig_hex)
}

fn signed_with(key_hex: &str, version: &str, exe: &[u8], sig_hex: &[u8]) -> bool {
    use ed25519_dalek::{Signature, VerifyingKey};
    let Some(key) = unhex(key_hex).and_then(|k| <[u8; 32]>::try_from(k).ok()) else { return false };
    let Ok(key) = VerifyingKey::from_bytes(&key) else { return false };
    let Some(sig) = std::str::from_utf8(sig_hex).ok().and_then(unhex).and_then(|s| <[u8; 64]>::try_from(s).ok()) else {
        return false;
    };
    let mut msg = format!("burrow-release-v1\n{version}\n").into_bytes();
    msg.extend_from_slice(exe);
    key.verify_strict(&msg, &Signature::from_bytes(&sig)).is_ok()
}

/// Leftover from the previous version after an update.
pub fn cleanup() {
    let _ = std::fs::remove_file(sys::exe_path().with_extension("old"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    // Same message layout as src/bin/burrow-sign.rs.
    fn sign(key: &SigningKey, version: &str, exe: &[u8]) -> Vec<u8> {
        let mut msg = format!("burrow-release-v1\n{version}\n").into_bytes();
        msg.extend_from_slice(exe);
        key.sign(&msg).to_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>().into_bytes()
    }

    #[test]
    fn signatures() {
        let key = SigningKey::from_bytes(&[7u8; 32]);
        let pubhex: String = key.verifying_key().as_bytes().iter().map(|b| format!("{b:02x}")).collect();
        let exe = b"MZ pretend exe".to_vec();
        let sig = sign(&key, "0.9.0", &exe);
        assert!(signed_with(&pubhex, "0.9.0", &exe, &sig), "good signature");
        let mut bad = exe.clone();
        bad[3] ^= 1;
        assert!(!signed_with(&pubhex, "0.9.0", &bad, &sig), "tampered exe");
        assert!(!signed_with(&pubhex, "9.9.9", &exe, &sig), "relabeled version");
        assert!(!signed_with(RELEASE_KEY, "0.9.0", &exe, &sig), "wrong key");
        assert!(!signed_with(&pubhex, "0.9.0", &exe, b"zz"), "garbage signature");
    }

    /// End-to-end with the real key: sign dist\Burrow.exe with burrow-sign first, then run with
    /// BURROW_SIG_CHECK=<version>. Skipped otherwise.
    #[test]
    fn real_release_signature() {
        let Ok(version) = std::env::var("BURROW_SIG_CHECK") else { return };
        let exe = std::fs::read("dist/Burrow.exe").expect("dist/Burrow.exe");
        let sig = std::fs::read("dist/Burrow.exe.sig").expect("dist/Burrow.exe.sig");
        assert!(signed_by_burrow(&version, &exe, &sig));
        assert!(!signed_by_burrow("99.0.0", &exe, &sig));
    }

    #[test]
    fn only_newer_versions() {
        assert!(newer("v0.8.1", "0.8.0"));
        assert!(!newer("v0.8.0", "0.8.0"));
        assert!(!newer("v0.7.9", "0.8.0"));
    }
}
