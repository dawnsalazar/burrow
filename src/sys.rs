//! Small Windows helpers: paths, registry, processes, elevation, single instance, the bunny icon.

use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, BOOL, ERROR_ALREADY_EXISTS, ERROR_CANCELLED, HWND, INVALID_HANDLE_VALUE, LPARAM, RECT,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{CreateMutexW, GetExitCodeProcess, WaitForSingleObject, INFINITE};
use windows_sys::Win32::UI::Shell::{ShellExecuteExW, ShellExecuteW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetWindowRect, GetWindowTextW, SetForegroundWindow, ShowWindow, SW_HIDE, SW_RESTORE,
    SW_SHOW, SW_SHOWNORMAL,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
pub const WINDOW_TITLE: &str = "Burrow";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn local_app_data() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into()))
}

pub fn app_dir() -> PathBuf {
    local_app_data().join("Burrow")
}

pub fn exe_path() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("burrow.exe"))
}

// ---------------------------------------------------------------- registry

pub fn engine_installed() -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
        .open_subkey(r"SYSTEM\CurrentControlSet\Services\ZeroTierOneService")
        .is_ok()
}

/// Windows' app theme (Settings > Personalization > Colors > Choose your mode).
pub fn windows_uses_dark_theme() -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme"))
        .map(|light| light == 0)
        .unwrap_or(false)
}

pub fn set_startup(enabled: bool) {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    if let Ok(key) = hkcu.open_subkey_with_flags(r"Software\Microsoft\Windows\CurrentVersion\Run", winreg::enums::KEY_ALL_ACCESS) {
        if enabled {
            let _ = key.set_value("Burrow", &format!("\"{}\" --minimized", exe_path().display()));
        } else {
            let _ = key.delete_value("Burrow");
        }
    }
}

// ---------------------------------------------------------------- processes

/// Lower-case names (without .exe) of every running process.
pub fn running_process_names() -> Vec<String> {
    let mut names = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return names;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();
                names.push(name.strip_suffix(".exe").unwrap_or(&name).to_string());
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    names
}

pub fn powershell(script: &str) -> (i32, String) {
    match Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        Ok(o) => (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).to_string()),
        Err(_) => (-1, String::new()),
    }
}

/// True for a Windows-style MAC like "7E-1A-2B-3C-4D-5E".
pub fn valid_mac(mac: &str) -> bool {
    mac.len() == 17
        && mac.split('-').count() == 6
        && mac.split('-').all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase()))
}

/// Name games show for a room's network, e.g. "Burrow - Sam's room".
pub fn adapter_name_for(room_name: &str) -> String {
    let clean: String = room_name
        .replace('\u{2019}', "'")
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '\'' | '_' | '.'))
        .take(36)
        .collect();
    let clean = clean.trim();
    if clean.is_empty() { "Burrow".into() } else { format!("Burrow - {clean}") }
}

/// The room's virtual adapter, found by MAC (its name changes once Burrow renames it):
/// (Windows network is Private?, current adapter name).
pub fn room_adapter_state(mac: &str) -> (Option<bool>, Option<String>) {
    if !valid_mac(mac) {
        return (None, None);
    }
    let (code, out) = powershell(&format!(
        "$a = Get-NetAdapter | Where-Object MacAddress -eq '{mac}' | Select-Object -First 1; \
         if ($a) {{ $p = Get-NetConnectionProfile -InterfaceIndex $a.ifIndex -ErrorAction SilentlyContinue; \
         [Console]::OutputEncoding = [Text.Encoding]::UTF8; \"$($p.NetworkCategory)|$($a.Name)\" }}"
    ));
    if code != 0 {
        return (None, None);
    }
    let out = out.trim();
    let Some((cat, name)) = out.split_once('|') else { return (None, None) };
    let private = match cat {
        "Public" => Some(false),
        "Private" | "DomainAuthenticated" => Some(true),
        _ => None,
    };
    (private, (!name.is_empty()).then(|| name.to_string()))
}

pub fn download(url: &str, dest: &std::path::Path) -> bool {
    // curl.exe ships with Windows 10 and 11, so no TLS library is needed in Burrow itself.
    Command::new("curl.exe")
        .args(["-sSfL", "--retry", "2", "-o"])
        .arg(dest)
        .arg(url)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

// ---------------------------------------------------------------- elevation

/// Runs this exe with "--helper <args>" as administrator and waits. None = the user said no.
pub fn run_elevated(args: &[&str]) -> Option<u32> {
    let params = std::iter::once("--helper")
        .chain(args.iter().copied())
        .map(|a| format!("\"{a}\""))
        .collect::<Vec<_>>()
        .join(" ");
    let file = wide(&exe_path().to_string_lossy());
    let verb = wide("runas");
    let params = wide(&params);
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = params.as_ptr();
        info.nShow = SW_HIDE;
        if ShellExecuteExW(&mut info) == 0 {
            let _cancelled = GetLastError() == ERROR_CANCELLED;
            return None;
        }
        if info.hProcess.is_null() {
            return Some(0);
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1u32;
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        Some(code)
    }
}

pub fn open_url(url: &str) {
    let op = wide("open");
    let file = wide(url);
    unsafe {
        ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL);
    }
}

// ---------------------------------------------------------------- single instance

/// True if this is the only Burrow running. The mutex lives until the process exits.
pub fn claim_single_instance() -> bool {
    let name = wide("Local\\Burrow.SingleInstance");
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if h.is_null() {
            return false;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(h);
            return false;
        }
        true
    }
}

/// Shows the already-running Burrow's main window. Other windows share the "Burrow" title (the
/// tray icon's hidden helper is a few pixels wide), so this looks for the big one specifically.
pub fn bring_existing_to_front() {
    unsafe extern "system" fn visit(hwnd: HWND, found: LPARAM) -> BOOL {
        let mut buf = [0u16; 64];
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if len > 0 && String::from_utf16_lossy(&buf[..len as usize]) == WINDOW_TITLE {
            let mut r: RECT = std::mem::zeroed();
            if GetWindowRect(hwnd, &mut r) != 0 && r.right - r.left >= 300 && r.bottom - r.top >= 300 {
                *(found as *mut HWND) = hwnd;
                return 0; // stop: this is the main window
            }
        }
        1
    }
    unsafe {
        let mut found: HWND = std::ptr::null_mut();
        EnumWindows(Some(visit), &mut found as *mut HWND as LPARAM);
        if found.is_null() {
            // Fall back to the first window with the title.
            let title = wide(WINDOW_TITLE);
            found = FindWindowW(std::ptr::null(), title.as_ptr());
        }
        if !found.is_null() {
            ShowWindow(found, SW_SHOW);
            ShowWindow(found, SW_RESTORE);
            SetForegroundWindow(found);
        }
    }
}

// ---------------------------------------------------------------- the bunny icon, drawn in code

/// RGBA pixels of the Burrow bunny at `size` x `size`.
pub fn bunny_rgba(size: u32) -> Vec<u8> {
    // (cx, cy, rx, ry, rgb) in a 40x40 design space, painted in order.
    const SHAPES: [(f32, f32, f32, f32, [u8; 3]); 9] = [
        (14.0, 10.0, 4.5, 9.0, [0xB9, 0xA7, 0xFF]),
        (26.0, 10.0, 4.5, 9.0, [0xB9, 0xA7, 0xFF]),
        (14.0, 10.0, 2.0, 6.0, [0xFF, 0xD9, 0xC7]),
        (26.0, 10.0, 2.0, 6.0, [0xFF, 0xD9, 0xC7]),
        (20.0, 25.0, 13.0, 13.0, [0x6A, 0x4C, 0xD6]),
        (15.5, 23.5, 2.0, 2.0, [0xFF, 0xFF, 0xFF]),
        (24.5, 23.5, 2.0, 2.0, [0xFF, 0xFF, 0xFF]),
        (20.0, 28.5, 2.4, 1.6, [0xFF, 0xD9, 0xC7]),
        (0.0, 0.0, 0.0, 0.0, [0, 0, 0]),
    ];
    const SS: u32 = 4;
    let scale = 40.0 / size as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (mut r, mut g, mut b, mut a) = (0u32, 0u32, 0u32, 0u32);
            for sy in 0..SS {
                for sx in 0..SS {
                    let px = (x as f32 + (sx as f32 + 0.5) / SS as f32) * scale;
                    let py = (y as f32 + (sy as f32 + 0.5) / SS as f32) * scale;
                    let mut hit = None;
                    for (cx, cy, rx, ry, c) in SHAPES.iter() {
                        if *rx > 0.0 && ((px - cx) / rx).powi(2) + ((py - cy) / ry).powi(2) <= 1.0 {
                            hit = Some(*c);
                        }
                    }
                    if let Some(c) = hit {
                        r += c[0] as u32;
                        g += c[1] as u32;
                        b += c[2] as u32;
                        a += 255;
                    }
                }
            }
            let n = SS * SS;
            let covered = a / 255;
            if covered == 0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                out.extend_from_slice(&[(r / covered) as u8, (g / covered) as u8, (b / covered) as u8, (a / n) as u8]);
            }
        }
    }
    out
}
