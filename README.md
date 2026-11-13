# Burrow

Play LAN games with friends, anywhere. No port forwarding, no router settings, no accounts.

Start a room, send your friends the code, and your PCs act like they're on the same home
network, so games' "LAN" and "Direct Connect" options just work.

## How it works

- **Engine:** Burrow runs on [ZeroTier](https://github.com/zerotier/ZeroTierOne), an open-source
  networking engine. On first launch Burrow installs it quietly (one Windows permission prompt).
- **Rooms:** the host's PC runs the room network itself, using ZeroTier's built-in controller.
  The room code is the network ID. Anyone with the code is let in while the host has Burrow open.
- **Friends list:** each Burrow broadcasts a small "hello" (name, status, current game) on the
  room's network (UDP 47820), so friends show up by name without a server.
- **Windows setup:** one click marks the room network as Private and renames it to
  "Burrow - <room>", so games can see each other and list the network by a friendly name.
- **Updates:** Burrow checks this repo's latest GitHub release and offers a newer `Burrow.exe`.

## Building

Needs Rust (`stable-x86_64-pc-windows-gnu`) and WinLibs MinGW (for `dlltool`):

```powershell
winget install Rustlang.Rustup
winget install BrechtSanders.WinLibs.POSIX.UCRT
.\build.ps1
```

The result is a single `dist\Burrow.exe` (about 1 MB). Microsoft's WebView2 loader is embedded
in it (`src\webview_loader.rs`).

## Releasing an update

1. Bump `version` in `Cargo.toml`.
2. Run `.\build.ps1`.
3. Make a GitHub release tagged `v<version>` with `dist\Burrow.exe` attached:
   `gh release create v0.1.1 dist\Burrow.exe --title "Burrow 0.1.1" --notes "What changed"`

Everyone's Burrow picks it up within a few hours, or right away from **Profile > Check for updates**.

`csharp-version/` holds the first prototype (C#/.NET). It isn't used anymore.
