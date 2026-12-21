//! "Burrow Helper": a tiny Windows service that makes every new Burrow room network game-ready
//! without a "Fix it for me" click or a Windows prompt.
//!
//! Each room is its own ZeroTier network, so Windows sees a brand-new adapter per room, calls it
//! "ZeroTier One [...]" and puts it on the Public profile (which hides games from friends). The
//! helper runs from Program Files as a service, watches the rooms Burrow lists in
//! %ProgramData%\Burrow\rooms.txt, and renames + marks private any of their adapters that need it.
//! Idle cost is one localhost request every few seconds; PowerShell only runs while fixing.

use std::collections::HashSet;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::time::Duration;

use serde_json::Value;
use windows_sys::Win32::System::Services::{
    RegisterServiceCtrlHandlerExW, SetServiceStatus, StartServiceCtrlDispatcherW, SERVICE_ACCEPT_STOP,
    SERVICE_CONTROL_INTERROGATE, SERVICE_CONTROL_STOP, SERVICE_RUNNING, SERVICE_START_PENDING, SERVICE_STATUS,
    SERVICE_STATUS_HANDLE, SERVICE_STOPPED, SERVICE_STOP_PENDING, SERVICE_TABLE_ENTRYW, SERVICE_WIN32_OWN_PROCESS,
};

use crate::{helper, sys, zt};

pub const NAME: &str = "BurrowHelper";

static STOP: AtomicBool = AtomicBool::new(false);
static STATUS: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Shared folder where the app lists its rooms for the helper.
pub fn shared_dir() -> PathBuf {
    PathBuf::from(std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into())).join("Burrow")
}

pub fn rooms_file() -> PathBuf {
    shared_dir().join("rooms.txt")
}

pub fn installed() -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
        .open_subkey(format!(r"SYSTEM\CurrentControlSet\Services\{NAME}"))
        .is_ok()
}

/// Called by the app whenever its room list changes. Failures are fine (helper not installed yet).
pub fn publish_rooms(ids: &[String]) {
    let text: String = ids.iter().filter(|id| valid_id(id)).map(|id| format!("{id}\n")).collect();
    let _ = std::fs::write(rooms_file(), text);
}

fn valid_id(id: &str) -> bool {
    id.len() == 16 && id.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

fn set_state(state: u32) {
    let h = STATUS.load(Ordering::SeqCst);
    if h.is_null() {
        return;
    }
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: if state == SERVICE_RUNNING { SERVICE_ACCEPT_STOP } else { 0 },
        dwWin32ExitCode: 0,
        dwServiceSpecificExitCode: 0,
        dwCheckPoint: 0,
        dwWaitHint: if state == SERVICE_RUNNING || state == SERVICE_STOPPED { 0 } else { 5000 },
    };
    unsafe {
        SetServiceStatus(h as SERVICE_STATUS_HANDLE, &status);
    }
}

unsafe extern "system" fn control(code: u32, _ty: u32, _data: *mut c_void, _ctx: *mut c_void) -> u32 {
    match code {
        SERVICE_CONTROL_STOP => {
            STOP.store(true, Ordering::SeqCst);
            set_state(SERVICE_STOP_PENDING);
            0
        }
        SERVICE_CONTROL_INTERROGATE => 0,
        _ => 120, // ERROR_CALL_NOT_IMPLEMENTED
    }
}

unsafe extern "system" fn service_main(_argc: u32, _argv: *mut *mut u16) {
    let name = wide(NAME);
    let h = RegisterServiceCtrlHandlerExW(name.as_ptr(), Some(control), std::ptr::null());
    STATUS.store(h as *mut c_void, Ordering::SeqCst);
    set_state(SERVICE_START_PENDING);
    set_state(SERVICE_RUNNING);
    watch();
    set_state(SERVICE_STOPPED);
}

/// Entry point for "burrow.exe --service" (started by Windows, not by people).
pub fn run() {
    let mut name = wide(NAME);
    let table = [
        SERVICE_TABLE_ENTRYW { lpServiceName: name.as_mut_ptr(), lpServiceProc: Some(service_main) },
        SERVICE_TABLE_ENTRYW { lpServiceName: std::ptr::null_mut(), lpServiceProc: None },
    ];
    unsafe {
        StartServiceCtrlDispatcherW(table.as_ptr());
    }
}

/// The current room list, cleaned up, as file text (for carrying over when the helper is refreshed).
pub fn valid_room_list() -> String {
    read_rooms().into_iter().map(|id| format!("{id}\n")).collect()
}

fn read_rooms() -> HashSet<String> {
    // Written by an unprivileged app, so treat it as untrusted: small, ids only, capped.
    let path = rooms_file();
    if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > 64 * 1024 {
        return HashSet::new();
    }
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .take(256)
        .map(|l| l.trim().to_string())
        .filter(|l| valid_id(l))
        .collect()
}

/// The watch loop: fix each Burrow room adapter once per appearance.
fn watch() {
    let mut engine = zt::ZeroTier::new();
    let mut done: HashSet<String> = HashSet::new(); // "id|name": adapter already fixed
    while !STOP.load(Ordering::SeqCst) {
        if !engine.has_token() {
            engine.load_token();
        }
        if let Ok(Value::Array(nets)) = engine.networks() {
            let rooms = read_rooms();
            let mut present = HashSet::new();
            for n in &nets {
                let (Some(id), Some(mac)) = (n["id"].as_str(), n["mac"].as_str()) else { continue };
                if !rooms.contains(id) || n["status"].as_str() != Some("OK") || !burrow_addresses(n) {
                    continue;
                }
                let name = n["name"].as_str().unwrap_or("");
                let key = format!("{id}|{name}");
                present.insert(key.clone());
                if done.contains(&key) {
                    continue;
                }
                let mac = mac.replace(':', "-").to_uppercase();
                if sys::valid_mac(&mac) && helper::fix_adapter(&mac, &sys::adapter_name_for(name)) == helper::OK {
                    done.insert(key);
                }
            }
            // A room that was left drops its adapter; fix it again if it comes back.
            done.retain(|k| present.contains(k));
        }
        for _ in 0..6 {
            if STOP.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}

/// Burrow rooms always hand out 10.147.x.x addresses. A network with any other address isn't a
/// Burrow room, so the helper leaves it alone even if someone lists its id in rooms.txt.
fn burrow_addresses(n: &Value) -> bool {
    let Some(addrs) = n["assignedAddresses"].as_array() else { return false };
    !addrs.is_empty()
        && addrs.iter().all(|a| {
            a.as_str()
                .and_then(|a| a.split('/').next())
                .and_then(|ip| ip.parse::<std::net::Ipv4Addr>().ok())
                .is_some_and(|ip| ip.octets()[0] == 10 && ip.octets()[1] == 147)
        })
}

/// True when the installed helper came from a different Burrow version than this one.
pub fn outdated() -> bool {
    if !installed() {
        return false;
    }
    let v: Option<String> = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Burrow")
        .and_then(|k| k.get_value("HelperVersion"))
        .ok();
    v.as_deref() != Some(crate::updater::VERSION)
}
