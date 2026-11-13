//! Tasks that need administrator rights. The main app launches "burrow.exe --helper ..." with the
//! "runas" verb, so Windows shows exactly one permission prompt per task.

use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::{Duration, Instant};

use crate::{presence, sys, zt};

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
        Some("fixnet") if args.len() >= 3 => fix_network(&args[1], &args[2]),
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
    OK
}

fn signed_by_zerotier(path: &str) -> bool {
    let p = path.replace('\'', "''");
    let (code, out) = sys::powershell(&format!(
        "$s = Get-AuthenticodeSignature -LiteralPath '{p}'; \
         if ($s.Status -eq 'Valid' -and $s.SignerCertificate.Subject -match 'ZeroTier') {{ 'OK' }} else {{ 'BAD' }}"
    ));
    code == 0 && out.trim() == "OK"
}

fn add_firewall_rules() {
    let exe = sys::exe_path().to_string_lossy().replace('\'', "''");
    let port = presence::PORT;
    sys::powershell(&format!(
        "Get-NetFirewallRule -Group 'Burrow' -ErrorAction SilentlyContinue | Remove-NetFirewallRule; \
         New-NetFirewallRule -DisplayName 'Burrow friends' -Group 'Burrow' -Direction Inbound -Protocol UDP \
           -LocalPort {port} -RemoteAddress 10.147.0.0/16 -Program '{exe}' -Action Allow -Profile Any | Out-Null; \
         New-NetFirewallRule -DisplayName 'Burrow ping' -Group 'Burrow' -Direction Inbound -Protocol ICMPv4 \
           -IcmpType 8 -RemoteAddress 10.147.0.0/16 -Action Allow -Profile Any | Out-Null"
    ));
}

/// Makes a room's virtual adapter game-friendly: renames it so games show "Burrow - <room>"
/// instead of "ZeroTier One [...]", and marks it a Private network so games can see each other.
fn fix_network(mac: &str, wanted_name: &str) -> u32 {
    // Only accept exactly what Burrow itself would produce.
    if !sys::valid_mac(mac) || !wanted_name.starts_with("Burrow") || sys::adapter_name_for(&wanted_name.replacen("Burrow - ", "", 1)) != wanted_name {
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
           $a = Get-NetAdapter | Where-Object MacAddress -eq '{mac}' | Select-Object -First 1; \
           if (-not $a) {{ Log 'adapter {mac} not found'; exit 3 }}; \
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
