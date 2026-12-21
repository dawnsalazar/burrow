//! Tasks that need administrator rights. The main app launches "burrow.exe --helper ..." with the
//! "runas" verb, so Windows shows exactly one permission prompt per task.

use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::{Duration, Instant};

use crate::{presence, service, sys, zt};

pub const OK: u32 = 0;
pub const BAD_ARGS: u32 = 1;
pub const BAD_SIGNATURE: u32 = 2;
pub const INSTALL_FAILED: u32 = 3;
pub const TOKEN_TIMEOUT: u32 = 4;
pub const FIX_FAILED: u32 = 5;
pub const NOT_STICKING: u32 = 6;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn run(args: &[String]) -> u32 {
    match args.first().map(String::as_str) {
        Some("setup") if args.len() >= 2 => setup(&args[1], args.get(2).map(String::as_str)),
        Some("fixnet") if args.len() >= 3 => fix_adapter(&args[1], &args[2]),
        Some("uninstall") => uninstall(args.get(1).map(String::as_str) == Some("engine")),
        Some("installhelper") if args.len() >= 3 => {
            install_service();
            add_firewall_rules();
            fix_adapter(&args[1], &args[2])
        }
        // After an update: refresh the helper copy and Burrow's firewall rules.
        Some("refreshhelper") => {
            add_firewall_rules();
            if install_service() { OK } else { INSTALL_FAILED }
        }
        _ => BAD_ARGS,
    }
}

/// Installs the engine (if an MSI is given), hands Burrow its API token, adds firewall rules.
fn setup(token_dest: &str, msi: Option<&str>) -> u32 {
    if let Some(msi) = msi.filter(|m| !m.is_empty()) {
        if !signed_by_zerotier(msi) {
            return BAD_SIGNATURE;
        }
        let status = Command::new("msiexec.exe")
            .args(["/i", msi, "/qn", "/norestart", "ZTHEADLESS=Yes"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        match status.ok().and_then(|s| s.code()) {
            Some(0) | Some(3010) => {}
            _ => return INSTALL_FAILED,
        }
    }

    let src = zt::program_data().join("authtoken.secret");
    let deadline = Instant::now() + Duration::from_secs(90);
    let token = loop {
        if let Ok(t) = std::fs::read_to_string(&src) {
            if !t.trim().is_empty() {
                break t.trim().to_string();
            }
        }
        if Instant::now() > deadline {
            return TOKEN_TIMEOUT;
        }
        std::thread::sleep(Duration::from_millis(500));
    };

    let dest = std::path::Path::new(token_dest);
    if let Some(dir) = dest.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::write(dest, token).is_err() {
        return INSTALL_FAILED;
    }

    add_firewall_rules();
    install_service();
    OK
}

/// Installs (or refreshes) the Burrow Helper service from a copy of this exe in Program Files,
/// where only administrators can change it, and opens %ProgramData%\Burrow so the app can list
/// its rooms there. Returns whether the service is installed afterwards.
pub fn install_service() -> bool {
    let program_files = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
    let dir = std::path::Path::new(&program_files).join("Burrow");
    let dest = dir.join("BurrowHelper.exe");
    let _ = std::fs::create_dir_all(&dir);

    let already = service::installed();
    if already {
        sc(&["stop", service::NAME]);
    }
    // The old helper may take a moment to exit and release its exe.
    let mut copied = false;
    for _ in 0..40 {
        if std::fs::copy(sys::exe_path(), &dest).is_ok() {
            copied = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    if !copied && !dest.exists() {
        return false;
    }

    // The shared folder belongs to administrators; ordinary users (by SID, so it works in any
    // language) may only read it and edit the one room-list file. The service treats that file as
    // untrusted input (see service::read_rooms).
    // Older helpers let users write anywhere in it, so start the folder over (remove_dir_all never
    // follows links someone may have planted) and carry over only the validated room ids.
    let shared = service::shared_dir();
    let rooms = service::rooms_file();
    let kept = service::valid_room_list();
    let _ = std::fs::remove_dir_all(&shared);
    let _ = std::fs::create_dir_all(&shared);
    let _ = std::fs::write(&rooms, kept);
    let icacls = |path: &std::path::Path, args: &[&str]| {
        let _ = Command::new("icacls.exe").arg(path).args(args).creation_flags(CREATE_NO_WINDOW).status();
    };
    icacls(&shared, &["/inheritance:r", "/grant:r", "*S-1-5-18:(OI)(CI)F", "*S-1-5-32-544:(OI)(CI)F", "*S-1-5-32-545:(OI)(CI)RX", "/Q"]);
    icacls(&rooms, &["/grant", "*S-1-5-32-545:M", "/Q"]);

    // Lets the app notice when this helper is older than the app and offer to refresh it.
    if let Ok((key, _)) = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE).create_subkey(r"SOFTWARE\Burrow") {
        let _ = key.set_value("HelperVersion", &crate::updater::VERSION);
    }

    let bin = format!("\"{}\" --service", dest.display());
    if already {
        sc(&["config", service::NAME, "binPath=", &bin, "start=", "auto"]);
    } else {
        sc(&["create", service::NAME, "binPath=", &bin, "start=", "auto", "DisplayName=", "Burrow Helper"]);
    }
    sc(&["description", service::NAME, "Keeps Burrow room networks private and named, so games can find friends."]);
    sc(&["failure", service::NAME, "reset=", "86400", "actions=", "restart/5000/restart/5000/restart/30000"]);
    sc(&["start", service::NAME]);
    service::installed()
}

/// Removes everything Burrow put outside the user's own folders: the helper service and its
/// Program Files copy, the shared room list, Burrow's firewall rules, and (if asked) the ZeroTier
/// engine Burrow installed. The app removes the per-user parts itself.
fn uninstall(remove_engine: bool) -> u32 {
    if service::installed() {
        sc(&["stop", service::NAME]);
        std::thread::sleep(Duration::from_secs(2));
        sc(&["delete", service::NAME]);
    }
    let program_files = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
    let dir = std::path::Path::new(&program_files).join("Burrow");
    for _ in 0..20 {
        if !dir.exists() || std::fs::remove_dir_all(&dir).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let _ = std::fs::remove_dir_all(service::shared_dir());
    sys::powershell("Get-NetFirewallRule -Group 'Burrow' -ErrorAction SilentlyContinue | Remove-NetFirewallRule");

    if remove_engine {
        // ZeroTier One's MSI product code, from Windows' list of installed programs.
        let (_, out) = sys::powershell(
            "$k = Get-ChildItem 'HKLM:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall','HKLM:\\SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall' -ErrorAction SilentlyContinue | \
             Get-ItemProperty | Where-Object { $_.DisplayName -like 'ZeroTier One*' -and $_.PSChildName -match '^\\{[0-9A-Fa-f-]+\\}$' } | Select-Object -First 1; \
             if ($k) { $k.PSChildName }",
        );
        let code = out.trim();
        if code.starts_with('{') && code.ends_with('}') && code.len() == 38 {
            let _ = Command::new("msiexec.exe")
                .args(["/x", code, "/qn", "/norestart"])
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
    }
    OK
}

fn sc(args: &[&str]) {
    let _ = Command::new("sc.exe").args(args).creation_flags(CREATE_NO_WINDOW).status();
}

fn signed_by_zerotier(path: &str) -> bool {
    let p = path.replace('\'', "''");
    let (code, out) = sys::powershell(&format!(
        "$s = Get-AuthenticodeSignature -LiteralPath '{p}'; \
         if ($s.Status -eq 'Valid' -and $s.SignerCertificate.Subject -match 'ZeroTier') {{ 'OK' }} else {{ 'BAD' }}"
    ));
    code == 0 && out.trim() == "OK"
}

/// Rooms make friends' PCs part of your network, but games never use these ports. Blocking them
/// from room addresses keeps file sharing (SMB/NetBIOS), RPC, Remote Desktop, WinRM and SSH
/// closed to room members even when Windows would otherwise allow them on a Private network.
/// Block rules win over allow rules in Windows Firewall.
const GUARD_TCP: &str = "22,135,139,445,3389,5985,5986";
const GUARD_UDP: &str = "137,138";

fn add_firewall_rules() {
    let exe = sys::exe_path().to_string_lossy().replace('\'', "''");
    let port = presence::PORT;
    sys::powershell(&format!(
        "Get-NetFirewallRule -Group 'Burrow' -ErrorAction SilentlyContinue | Remove-NetFirewallRule; \
         New-NetFirewallRule -DisplayName 'Burrow friends' -Group 'Burrow' -Direction Inbound -Protocol UDP \
           -LocalPort {port} -RemoteAddress 10.147.0.0/16 -Program '{exe}' -Action Allow -Profile Any | Out-Null; \
         New-NetFirewallRule -DisplayName 'Burrow ping' -Group 'Burrow' -Direction Inbound -Protocol ICMPv4 \
           -IcmpType 8 -RemoteAddress 10.147.0.0/16 -Action Allow -Profile Any | Out-Null; \
         New-NetFirewallRule -DisplayName 'Burrow sharing guard (TCP)' -Group 'Burrow' -Direction Inbound -Protocol TCP \
           -LocalPort {GUARD_TCP} -RemoteAddress 10.147.0.0/16 -Action Block -Profile Any | Out-Null; \
         New-NetFirewallRule -DisplayName 'Burrow sharing guard (UDP)' -Group 'Burrow' -Direction Inbound -Protocol UDP \
           -LocalPort {GUARD_UDP} -RemoteAddress 10.147.0.0/16 -Action Block -Profile Any | Out-Null"
    ));
}

/// Makes a room's virtual adapter game-friendly: renames it so games show "Burrow - <room>"
/// instead of "ZeroTier One [...]", and marks it a Private network so games can see each other.
pub fn fix_adapter(mac: &str, wanted_name: &str) -> u32 {
    // Only accept exactly what Burrow itself would produce.
    let name_ok = wanted_name == "Burrow"
        || wanted_name
            .strip_prefix("Burrow - ")
            .is_some_and(|room| sys::adapter_name_for(room) == wanted_name);
    if !sys::valid_mac(mac) || !name_ok {
        return BAD_ARGS;
    }
    let name = wanted_name.replace('\'', "''");
    let alt = format!("{name} {}", mac[12..].replace('-', ""));
    let log = sys::app_dir().join("fix.log").to_string_lossy().replace('\'', "''");
    // Adapters are piped as objects, never matched by -Name: ZeroTier's "[network id]" names are
    // wildcard patterns to PowerShell, which made the rename silently miss the adapter.
    let (code, _) = sys::powershell(&format!(
        "$log = '{log}'; function Log($m) {{ Add-Content -LiteralPath $log -Value ((Get-Date -Format s) + '  ' + $m) -Encoding UTF8 }}; \
         try {{ \
           $a = Get-NetAdapter | Where-Object {{ $_.MacAddress -eq '{mac}' -and $_.InterfaceDescription -like 'ZeroTier*' }} | Select-Object -First 1; \
           if (-not $a) {{ Log 'ZeroTier adapter {mac} not found'; exit 3 }}; \
           Log ('before: ' + $a.Name); \
           if ($a.Name -ne '{name}' -and $a.Name -ne '{alt}') {{ \
             try {{ $a | Rename-NetAdapter -NewName '{name}' -ErrorAction Stop }} \
             catch {{ Log ('rename failed: ' + $_); $a | Rename-NetAdapter -NewName '{alt}' -ErrorAction Stop }} }}; \
           Set-NetConnectionProfile -InterfaceIndex $a.ifIndex -NetworkCategory Private -ErrorAction Stop; \
           Start-Sleep -Seconds 2; \
           $b = Get-NetAdapter -InterfaceIndex $a.ifIndex; \
           $cat = (Get-NetConnectionProfile -InterfaceIndex $a.ifIndex).NetworkCategory; \
           Log ('after: ' + $b.Name + ' / ' + $cat); \
           if (($b.Name -ne '{name}' -and $b.Name -ne '{alt}') -or $cat -eq 'Public') {{ exit 6 }}; \
           exit 0 \
         }} catch {{ Log ('error: ' + $_); exit 5 }}"
    ));
    match code {
        0 => OK,
        6 => NOT_STICKING,
        _ => FIX_FAILED,
    }
}
