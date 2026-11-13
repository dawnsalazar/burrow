using System.Text.Json;
using Microsoft.Win32;

namespace Burrow;

internal sealed class Profile
{
    public string Name { get; set; } = "";
    public string Status { get; set; } = "online"; // online | away | invisible
    public bool Startup { get; set; }
    public bool Notify { get; set; } = true;
    public bool Dark { get; set; }
}

internal sealed class RoomInfo
{
    public string Id { get; set; } = "";
    public string Name { get; set; } = "";
    public bool IsHost { get; set; }
    public DateTime LastUsed { get; set; }
}

internal sealed class Settings
{
    public Profile Profile { get; set; } = new();
    public bool EngineSetupDone { get; set; }
    public List<RoomInfo> Rooms { get; set; } = [];
    public string? CurrentRoom { get; set; }

    private static readonly JsonSerializerOptions Opts = new() { WriteIndented = true };

    public static Settings Load()
    {
        try
        {
            if (File.Exists(Paths.Settings))
                return JsonSerializer.Deserialize<Settings>(File.ReadAllText(Paths.Settings)) ?? new Settings();
        }
        catch { /* corrupt file: start fresh */ }
        return new Settings();
    }

    public void Save()
    {
        Directory.CreateDirectory(Paths.AppData);
        string tmp = Paths.Settings + ".tmp";
        File.WriteAllText(tmp, JsonSerializer.Serialize(this, Opts));
        File.Move(tmp, Paths.Settings, true);
    }
}

internal static class Startup
{
    private const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";

    public static void Apply(bool enabled)
    {
        using var key = Registry.CurrentUser.OpenSubKey(RunKey, writable: true);
        if (key == null) return;
        if (enabled) key.SetValue("Burrow", $"\"{Paths.Exe}\" --minimized");
        else key.DeleteValue("Burrow", throwOnMissingValue: false);
    }
}
