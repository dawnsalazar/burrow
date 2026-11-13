using System.Diagnostics;

namespace Burrow;

internal sealed record GameInfo(string Name, string Tip);

/// <summary>Spots well-known LAN-capable games by process name so Burrow can show a friendly tip.</summary>
internal static class Games
{
    private const string Generic = "Look for a LAN or Direct Connect option. If it asks for an IP, use the host's LAN address from Burrow.";

    private static readonly Dictionary<string, GameInfo> Known = new(StringComparer.OrdinalIgnoreCase)
    {
        ["Stardew Valley"] = new("Stardew Valley", "Open Co-op, then Join LAN Game. Your friends' farms show up there."),
        ["StardewModdingAPI"] = new("Stardew Valley", "Open Co-op, then Join LAN Game. Your friends' farms show up there."),
        ["Terraria"] = new("Terraria", "Choose Multiplayer, then Join via IP, and type the host's LAN address."),
        ["tModLoader"] = new("Terraria", "Choose Multiplayer, then Join via IP, and type the host's LAN address."),
        ["Minecraft.Windows"] = new("Minecraft", "Open the Friends tab. Worlds in this room appear under LAN Games."),
        ["valheim"] = new("Valheim", Generic),
        ["factorio"] = new("Factorio", Generic),
        ["dontstarve_steam_x64"] = new("Don't Starve Together", Generic),
        ["AoE2DE_s"] = new("Age of Empires II", Generic),
        ["ProjectZomboid64"] = new("Project Zomboid", Generic),
        ["Starbound"] = new("Starbound", Generic),
        ["7DaysToDie"] = new("7 Days to Die", Generic),
        ["CoreKeeper"] = new("Core Keeper", Generic),
        ["Raft"] = new("Raft", Generic),
        ["Lethal Company"] = new("Lethal Company", Generic),
        ["Borderlands2"] = new("Borderlands 2", Generic),
        ["left4dead2"] = new("Left 4 Dead 2", Generic),
    };

    private static GameInfo? _cached;
    private static DateTime _checkedAt = DateTime.MinValue;

    /// <summary>Checks running processes at most every 5 seconds (cheap enough for slow PCs).</summary>
    public static GameInfo? Detect()
    {
        if (DateTime.UtcNow - _checkedAt < TimeSpan.FromSeconds(5)) return _cached;
        _checkedAt = DateTime.UtcNow;
        _cached = null;
        foreach (var p in Process.GetProcesses())
        {
            try
            {
                if (_cached == null && Known.TryGetValue(p.ProcessName, out var g)) _cached = g;
            }
            finally { p.Dispose(); }
        }
        return _cached;
    }
}
