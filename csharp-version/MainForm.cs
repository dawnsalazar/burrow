using System.Text.Json.Nodes;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

namespace Burrow;

internal sealed class MainForm : Form
{
    private readonly AppCore _core = new();
    private readonly WebView2 _web = new() { Dock = DockStyle.Fill };
    private readonly NotifyIcon _tray = new();
    private readonly System.Windows.Forms.Timer _timer = new() { Interval = 1500 };
    private readonly bool _startMinimized;
    private string _lastState = "";
    private bool _quitting;
    private bool _toldAboutTray;

    private static readonly string[] AllowedLinks =
    [
        "https://github.com/zerotier/ZeroTierOne",
        "https://www.zerotier.com/",
    ];

    public MainForm(bool startMinimized)
    {
        _startMinimized = startMinimized;
        Text = NativeBridge.WindowTitle;
        Icon = NativeBridge.MakeIcon(64);
        ClientSize = new Size(1080, 760);
        MinimumSize = new Size(440, 620);
        StartPosition = FormStartPosition.CenterScreen;
        BackColor = _core.S.Profile.Dark ? Color.FromArgb(0x15, 0x12, 0x1F) : Color.FromArgb(0xF4, 0xF1, 0xFB);
        Controls.Add(_web);

        _tray.Icon = NativeBridge.MakeIcon(32);
        _tray.Text = "Burrow";
        _tray.Visible = true;
        _tray.DoubleClick += (_, _) => ShowFromTray();
        var menu = new ContextMenuStrip();
        menu.Items.Add("Open Burrow", null, (_, _) => ShowFromTray());
        menu.Items.Add("Quit", null, (_, _) => { _quitting = true; Close(); });
        _tray.ContextMenuStrip = menu;

        _core.WindowIsActive = () => Visible && ContainsFocus;
        _core.Notify = (title, text) => _tray.ShowBalloonTip(4000, title, text, ToolTipIcon.None);

        _timer.Tick += async (_, _) => { await _core.TickAsync(); PushState(); };
    }

    protected override async void OnLoad(EventArgs e)
    {
        // Launched at Windows startup: load invisibly, then live in the tray until opened.
        if (_startMinimized) Opacity = 0;
        base.OnLoad(e);
        await InitAsync();
    }

    protected override void OnShown(EventArgs e)
    {
        base.OnShown(e);
        if (_startMinimized) { Hide(); Opacity = 1; }
    }

    private async Task InitAsync()
    {
        var env = await CoreWebView2Environment.CreateAsync(null, Paths.WebViewData);
        _web.DefaultBackgroundColor = BackColor;
        await _web.EnsureCoreWebView2Async(env);
        var cw = _web.CoreWebView2;
        cw.Settings.AreDefaultContextMenusEnabled = false;
        cw.Settings.IsStatusBarEnabled = false;
        cw.Settings.IsZoomControlEnabled = false;
#if !DEBUG
        cw.Settings.AreDevToolsEnabled = false;
        cw.Settings.AreBrowserAcceleratorKeysEnabled = false;
#endif
        string www = Path.Combine(AppContext.BaseDirectory, "wwwroot");
        cw.SetVirtualHostNameToFolderMapping("burrow.local", www, CoreWebView2HostResourceAccessKind.DenyCors);
        cw.NewWindowRequested += (_, a) => a.Handled = true;
        cw.NavigationStarting += (_, a) =>
        {
            if (!a.Uri.StartsWith("https://burrow.local/", StringComparison.Ordinal)) a.Cancel = true;
        };
        cw.WebMessageReceived += OnWebMessage;
        cw.Navigate("https://burrow.local/index.html");

        await _core.TickAsync();
        _timer.Start();
    }

    private async void OnWebMessage(object? sender, CoreWebView2WebMessageReceivedEventArgs e)
    {
        JsonNode? msg;
        try { msg = JsonNode.Parse(e.WebMessageAsJson); } catch { return; }
        int id = msg?["id"]?.GetValue<int>() ?? 0;
        string cmd = msg?["cmd"]?.GetValue<string>() ?? "";
        var args = msg?["args"];
        var reply = new JsonObject { ["id"] = id };
        try
        {
            JsonNode? data = cmd switch
            {
                "ready" => null,
                "copy" => Copy(args?["text"]?.GetValue<string>() ?? ""),
                "openLink" => OpenLink(args?["url"]?.GetValue<string>() ?? ""),
                _ => await Run(cmd, args),
            };
            reply["ok"] = true;
            reply["data"] = data;
        }
        catch (UserError ex) { reply["ok"] = false; reply["error"] = ex.Message; }
        catch (Exception) { reply["ok"] = false; reply["error"] = "Something went wrong. Try the check-up, or try again."; }

        _web.CoreWebView2?.PostWebMessageAsJson(reply.ToJsonString());
        _lastState = "";
        PushState();
    }

    private async Task<JsonNode?> Run(string cmd, JsonNode? args)
    {
        // Show the busy text while long tasks run.
        var task = _core.HandleAsync(cmd, args);
        while (!task.IsCompleted)
        {
            PushState();
            await Task.WhenAny(task, Task.Delay(300));
        }
        return await task;
    }

    private static JsonNode? Copy(string text)
    {
        if (text.Length > 0) Clipboard.SetText(text);
        return null;
    }

    private static JsonNode? OpenLink(string url)
    {
        if (AllowedLinks.Any(l => url.StartsWith(l, StringComparison.Ordinal)))
            System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(url) { UseShellExecute = true });
        return null;
    }

    private void PushState()
    {
        if (_web.CoreWebView2 == null) return;
        var state = _core.Snapshot();
        string json = state.ToJsonString();
        if (json == _lastState) return;
        _lastState = json;
        _web.CoreWebView2.PostWebMessageAsJson(new JsonObject { ["event"] = "state", ["data"] = state }.ToJsonString());
        var dark = state["profile"]?["dark"]?.GetValue<bool>() == true;
        BackColor = dark ? Color.FromArgb(0x15, 0x12, 0x1F) : Color.FromArgb(0xF4, 0xF1, 0xFB);
    }

    private void ShowFromTray()
    {
        Show();
        if (WindowState == FormWindowState.Minimized) WindowState = FormWindowState.Normal;
        Activate();
    }

    protected override void WndProc(ref Message m)
    {
        if (m.Msg == NativeBridge.ShowMessage) { ShowFromTray(); return; }
        base.WndProc(ref m);
    }

    protected override void OnFormClosing(FormClosingEventArgs e)
    {
        // While in a room, keep running in the tray so friends can still find you.
        if (!_quitting && e.CloseReason == CloseReason.UserClosing && _core.S.CurrentRoom != null)
        {
            e.Cancel = true;
            Hide();
            if (!_toldAboutTray)
            {
                _toldAboutTray = true;
                _tray.ShowBalloonTip(4000, "Burrow is still here", "You're still in your room. Right-click the bunny to quit.", ToolTipIcon.None);
            }
            return;
        }
        base.OnFormClosing(e);
    }

    protected override void OnFormClosed(FormClosedEventArgs e)
    {
        _timer.Stop();
        _tray.Visible = false;
        _tray.Dispose();
        _core.Dispose();
        base.OnFormClosed(e);
    }
}
