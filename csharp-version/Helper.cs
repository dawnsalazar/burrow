using System.Diagnostics;
using System.Text.RegularExpressions;

namespace Burrow;

/// <summary>
/// Tasks that need administrator rights. The main app launches "Burrow.exe --helper ..." with the
/// "runas" verb, so Windows shows exactly one permission prompt per task.
/// </summary>
internal static class Helper
{
    public const int Ok = 0, BadArgs = 1, BadSignature = 2, InstallFailed = 3, TokenTimeout = 4, FixFailed = 5;

    public static int Run(string[] args)
    {
        try
        {
            return args.FirstOrDefault() switch
            {
                "setup" when args.Length >= 2 => Setup(args[1], args.Length >= 3 ? args[2] : null),
                "fixnet" when args.Length >= 2 => FixNetwork(args[1]),
                _ => BadArgs,
            };
        }
        catch
        {
            return InstallFailed;
        }
    }

    /// <summary>Install the engine (if an MSI is given), hand Burrow its API token, add firewall rules.</summary>
    private static int Setup(string tokenDest, string? msiPath)
    {
        if (!string.IsNullOrEmpty(msiPath))
        {
            if (!IsSignedByZeroTier(msiPath)) return BadSignature;

            var msi = Process.Start(new ProcessStartInfo("msiexec.exe",
                $"/i \"{msiPath}\" /qn /norestart ZTHEADLESS=Yes")
            { UseShellExecute = false, CreateNoWindow = true })!;
            msi.WaitForExit();
            if (msi.ExitCode != 0 && msi.ExitCode != 3010) return InstallFailed;
        }

        string src = Path.Combine(Paths.ZeroTierProgramData, "authtoken.secret");
        var deadline = DateTime.UtcNow.AddSeconds(90);
        while (!File.Exists(src))
        {
            if (DateTime.UtcNow > deadline) return TokenTimeout;
            Thread.Sleep(500);
        }

        Directory.CreateDirectory(Path.GetDirectoryName(tokenDest)!);
        File.WriteAllText(tokenDest, File.ReadAllText(src).Trim());

        AddFirewallRules();
        return Ok;
    }

    private static bool IsSignedByZeroTier(string path)
    {
        string p = path.Replace("'", "''");
        var (code, output) = PowerShell(
            $"$s = Get-AuthenticodeSignature -LiteralPath '{p}'; " +
            "if ($s.Status -eq 'Valid' -and $s.SignerCertificate.Subject -match 'ZeroTier') { 'OK' } else { 'BAD' }");
        return code == 0 && output.Trim() == "OK";
    }

    private static void AddFirewallRules()
    {
        string exe = Paths.Exe.Replace("'", "''");
        PowerShell(
            "Get-NetFirewallRule -Group 'Burrow' -ErrorAction SilentlyContinue | Remove-NetFirewallRule; " +
            $"New-NetFirewallRule -DisplayName 'Burrow friends' -Group 'Burrow' -Direction Inbound -Protocol UDP " +
            $"-LocalPort {Presence.Port} -RemoteAddress 10.147.0.0/16 -Program '{exe}' -Action Allow -Profile Any | Out-Null; " +
            "New-NetFirewallRule -DisplayName 'Burrow ping' -Group 'Burrow' -Direction Inbound -Protocol ICMPv4 " +
            "-IcmpType 8 -RemoteAddress 10.147.0.0/16 -Action Allow -Profile Any | Out-Null");
    }

    /// <summary>Mark a room's virtual adapter as a Private network so games can see each other.</summary>
    private static int FixNetwork(string networkId)
    {
        if (!Regex.IsMatch(networkId, "^[0-9a-f]{16}$")) return BadArgs;
        var (code, _) = PowerShell(
            $"Set-NetConnectionProfile -InterfaceAlias 'ZeroTier One [{networkId}]' -NetworkCategory Private -ErrorAction Stop");
        return code == 0 ? Ok : FixFailed;
    }

    private static (int code, string output) PowerShell(string script)
    {
        var psi = new ProcessStartInfo("powershell.exe")
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
        };
        psi.ArgumentList.Add("-NoProfile");
        psi.ArgumentList.Add("-NonInteractive");
        psi.ArgumentList.Add("-ExecutionPolicy");
        psi.ArgumentList.Add("Bypass");
        psi.ArgumentList.Add("-Command");
        psi.ArgumentList.Add(script);
        using var p = Process.Start(psi)!;
        string output = p.StandardOutput.ReadToEnd();
        p.StandardError.ReadToEnd();
        p.WaitForExit();
        return (p.ExitCode, output);
    }

    /// <summary>Launch this exe elevated with the given helper arguments and wait. Null = user said no.</summary>
    public static async Task<int?> RunElevatedAsync(params string[] helperArgs)
    {
        var psi = new ProcessStartInfo(Paths.Exe)
        {
            UseShellExecute = true,
            Verb = "runas",
            WindowStyle = ProcessWindowStyle.Hidden,
        };
        psi.ArgumentList.Add("--helper");
        foreach (var a in helperArgs) psi.ArgumentList.Add(a);
        try
        {
            using var p = Process.Start(psi)!;
            await p.WaitForExitAsync();
            return p.ExitCode;
        }
        catch (System.ComponentModel.Win32Exception ex) when (ex.NativeErrorCode == 1223)
        {
            return null; // The user dismissed the Windows permission prompt.
        }
    }
}
