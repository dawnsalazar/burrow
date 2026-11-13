namespace Burrow;

internal static class Program
{
    [STAThread]
    private static int Main(string[] args)
    {
        // Elevated one-shot tasks (engine setup, firewall fix) re-launch this exe with --helper.
        if (args.Length > 0 && args[0] == "--helper")
            return Helper.Run(args.Skip(1).ToArray());

        using var mutex = new Mutex(true, "Burrow.SingleInstance", out bool first);
        if (!first)
        {
            NativeBridge.BringExistingToFront();
            return 0;
        }

        ApplicationConfiguration.Initialize();
        bool minimized = args.Contains("--minimized");
        Application.Run(new MainForm(minimized));
        return 0;
    }
}
