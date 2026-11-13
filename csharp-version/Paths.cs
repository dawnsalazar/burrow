namespace Burrow;

internal static class Paths
{
    public static string AppData { get; } = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Burrow");

    public static string Settings => Path.Combine(AppData, "settings.json");
    public static string Token => Path.Combine(AppData, "authtoken.secret");
    public static string WebViewData => Path.Combine(AppData, "WebView2");
    public static string Downloads => Path.Combine(Path.GetTempPath(), "Burrow");

    public static string ZeroTierProgramData => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData), "ZeroTier", "One");

    /// <summary>Copy of the token that ZeroTier's own tray UI makes, if the user ever ran it.</summary>
    public static string ZeroTierUiToken => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "ZeroTier", "authtoken.secret");

    public static string Exe => Environment.ProcessPath ?? Application.ExecutablePath;
}
