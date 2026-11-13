using System.Drawing.Drawing2D;
using System.Management;
using System.Runtime.InteropServices;

namespace Burrow;

internal static class NativeBridge
{
    public static readonly int ShowMessage = RegisterWindowMessage("Burrow.ShowWindow");
    public const string WindowTitle = "Burrow";

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int RegisterWindowMessage(string msg);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr FindWindow(string? cls, string title);

    [DllImport("user32.dll")]
    private static extern bool PostMessage(IntPtr hwnd, int msg, IntPtr w, IntPtr l);

    /// <summary>A second launch just asks the running Burrow to show itself.</summary>
    public static void BringExistingToFront()
    {
        var hwnd = FindWindow(null, WindowTitle);
        if (hwnd != IntPtr.Zero) PostMessage(hwnd, ShowMessage, IntPtr.Zero, IntPtr.Zero);
    }

    /// <summary>Windows network category of a room's virtual adapter: true = Private, false = Public, null = not found.</summary>
    public static bool? IsRoomNetworkPrivate(string networkId)
    {
        try
        {
            using var searcher = new ManagementObjectSearcher(
                new ManagementScope(@"root\StandardCimv2"),
                new ObjectQuery("SELECT InterfaceAlias, NetworkCategory FROM MSFT_NetConnectionProfile"));
            foreach (ManagementObject mo in searcher.Get())
            {
                using (mo)
                {
                    if ((mo["InterfaceAlias"] as string) == $"ZeroTier One [{networkId}]")
                        return Convert.ToInt32(mo["NetworkCategory"]) != 0;
                }
            }
        }
        catch { }
        return null;
    }

    /// <summary>Draws the little bunny logo, so no icon file is needed.</summary>
    public static Icon MakeIcon(int size)
    {
        using var bmp = new Bitmap(size, size);
        using (var g = Graphics.FromImage(bmp))
        {
            g.SmoothingMode = SmoothingMode.AntiAlias;
            float s = size / 40f;
            using var ear = new SolidBrush(Color.FromArgb(0xB9, 0xA7, 0xFF));
            using var inner = new SolidBrush(Color.FromArgb(0xFF, 0xD9, 0xC7));
            using var head = new SolidBrush(Color.FromArgb(0x6A, 0x4C, 0xD6));
            g.FillEllipse(ear, 9.5f * s, 1 * s, 9 * s, 18 * s);
            g.FillEllipse(ear, 21.5f * s, 1 * s, 9 * s, 18 * s);
            g.FillEllipse(inner, 12 * s, 4 * s, 4 * s, 12 * s);
            g.FillEllipse(inner, 24 * s, 4 * s, 4 * s, 12 * s);
            g.FillEllipse(head, 7 * s, 12 * s, 26 * s, 26 * s);
            g.FillEllipse(Brushes.White, 13.5f * s, 21.5f * s, 4 * s, 4 * s);
            g.FillEllipse(Brushes.White, 22.5f * s, 21.5f * s, 4 * s, 4 * s);
            g.FillEllipse(inner, 17.6f * s, 26.9f * s, 4.8f * s, 3.2f * s);
        }
        IntPtr h = bmp.GetHicon();
        var icon = (Icon)Icon.FromHandle(h).Clone();
        DestroyIcon(h);
        return icon;
    }

    [DllImport("user32.dll")]
    private static extern bool DestroyIcon(IntPtr handle);
}
