![Burrow and ZeroTier](docs/images/Burrow-and-ZeroTier.jpg)
![Getting started with Burrow](docs/images/Burrow-getting-started.jpg)
![Playing together in Burrow](docs/images/Burrow-playing-together.jpg)

# Burrow 🐰

**Play LAN games with friends, anywhere.** No port forwarding, no router settings, no accounts.

Create a room, send your friends the code, and your PCs act like they're on the same home
network, so games' **LAN** and **Direct Connect** options just work.

🔒 Wondering if it's safe? Read [Security](SECURITY.md).

## Download

Grab **`Burrow.exe`** from the [latest release](https://github.com/dawnsalazar/burrow/releases/latest)
and run it. It's a single file of about 1 MB, with nothing to unzip.

The first time you open it, Burrow:

1. asks what your friends should call you
2. sets up the network engine for you (Windows asks once if Burrow can make changes; pick **Yes**)

That's it. Burrow keeps itself up to date.

> **"Windows protected your PC"?** Burrow isn't code-signed yet, so Windows SmartScreen may warn
> the first time. Click **More info**, then **Run anyway**.

## Using it

- **Create Room** gives you a room code like `D0AA-9ECA-277A-02F0`. Send it to your friends.
- **Join Room**: paste a friend's code to hop into their room.
- In the room you'll see everyone's bunny, what they're playing, and whether you're connected
  **Direct** (fastest) or **Relayed** (still works, a little slower).
- Start your game and use its LAN or Direct Connect option. If it asks for an IP address, use
  the **LAN address** Burrow shows.
- If something's off, **Something not working?** runs a friendly check-up. Its
  **Fix it for me** button sorts out the usual Windows problem (games hidden on a "Public" network).
  It also renames the network so games list it as "Burrow - your room".
- Pick your bunny (6 styles, 8 colors, 8 backgrounds) by clicking your portrait in your profile.
  Burrow follows Windows' light or dark mode, or you can choose.

The host needs Burrow open to let new friends in. While you're in a room, closing the window keeps
Burrow in the tray (the bunny icon) so friends can still reach you.

## How it works

- **Engine:** Burrow runs on [ZeroTier](https://github.com/zerotier/ZeroTierOne), an open-source
  networking engine. Burrow installs it quietly in the background, with no ZeroTier windows or account.
- **Rooms:** the host's PC runs the room itself, using ZeroTier's built-in controller, so there's no
  Burrow server. The room code is the network ID. Anyone with the code is let in while the host
  has Burrow open, unless the host turns on **Ask before letting new friends in**.
- **Friends list:** each Burrow sends a small "hello" over the room's network (UDP 47820) with
  its name, bunny and current game, so friends show up without a server.
- **Firewall:** Burrow only opens its own small rules, limited to Burrow room addresses
  (`10.147.0.0/16`), and blocks sharing ports from those addresses (see [Security](SECURITY.md)).
- **Updates:** Burrow checks this repo's latest GitHub release a few seconds after it opens and
  every 6 hours. It only installs files from this repo's releases that carry a valid signature.

## Building from source

Needs Rust (`stable-x86_64-pc-windows-gnu`) and WinLibs MinGW (for `dlltool`):

```powershell
winget install Rustlang.Rustup
winget install BrechtSanders.WinLibs.POSIX.UCRT
.\build.ps1
```

The result is a single `dist\Burrow.exe`. Microsoft's WebView2 loader is embedded in it
(see `src\webview_loader.rs`). The interface is plain HTML/CSS/JS in `ui\`.

### Releasing an update

1. Bump `version` in `Cargo.toml`.
2. Run `.\release.ps1 -Notes "What changed"`. It builds, signs `Burrow.exe` with the release key
   (`%USERPROFILE%\.burrow-keys\release.key`, never committed), and publishes a release tagged
   `v<version>` with `Burrow.exe`, `Burrow.exe.sig` and the file's SHA-256 in the notes.

Everyone's Burrow picks it up within a few hours, or right away from **Profile > Check for updates**.
Releases without a valid `Burrow.exe.sig` are never offered. Pre-releases aren't offered either.

The signing tool is `src/bin/burrow-sign.rs`. Back up the key somewhere safe and offline: without
it, no future update can be installed automatically.

## Project layout

| Path | What's there |
| --- | --- |
| `src/` | The Windows app (Rust: tao + wry + tray-icon) |
| `ui/` | The interface (HTML, CSS, JavaScript) |
| `vendor/` | Microsoft's redistributable `WebView2Loader.dll`, embedded at build time |
| `csharp-version/` | The first prototype (C#/.NET), kept for reference and no longer used |
