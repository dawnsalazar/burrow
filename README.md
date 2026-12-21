![Burrow and ZeroTier](docs/images/Burrow-and-ZeroTier.jpg)
![Getting started with Burrow](docs/images/Burrow-getting-started.jpg)
![Playing together in Burrow](docs/images/Burrow-playing-together.jpg)

# Burrow 🐰

**Play LAN games with friends, anywhere.** No port forwarding, no router settings, no accounts.

Create a room, send your friends the code, and your PCs act like they're on the same home
network, so games' **LAN** and **Direct Connect** options just work.

🔒 Wondering if it's safe? Read [Security, honestly](#security-honestly) below.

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
  (`10.147.0.0/16`), and blocks sharing ports from those addresses (see below).
- **Updates:** Burrow checks this repo's latest GitHub release a few seconds after it opens and
  every 6 hours. It only installs files from this repo's releases that carry a valid signature.

## Security, honestly

Burrow is a free hobby project made by one person. **No one has professionally audited it.**
This section says plainly what Burrow does, what protects you, and what doesn't yet, so you can
decide for yourself.

**The short version:** Burrow is meant for playing with friends and family you trust. Don't use it
for rooms with strangers, or on a work or school computer.

### What Burrow knows and sends

- There are no Burrow servers, accounts, ads or tracking. Nothing about you is sent to me.
- Your name, bunny and current game go only to the people in your room.
- Burrow talks to:
  - **ZeroTier's network**, to find your friends' PCs. When a direct connection isn't possible,
    ZeroTier's servers pass along your traffic, still encrypted, so they can't read it.
  - **GitHub**, to check for updates.
  - **download.zerotier.com**, once, to install ZeroTier.
  - **Google Fonts**, for the app's font. This means Google sees your IP address when Burrow opens.
- Burrow keeps its files in `%LOCALAPPDATA%\Burrow`: your name and bunny, your room list, and a copy
  of ZeroTier's local access key. Any program running under your Windows account could read that key
  and control ZeroTier on your PC.

### What being in a room means

- Everyone in a room is on a private network with your PC, as if you were on the same home Wi-Fi.
  That's what makes LAN games work. ZeroTier encrypts this traffic between PCs.
- It also means people in your room can reach programs on your PC that accept network connections,
  like game servers, media servers or developer tools.
- To limit that, Burrow's firewall rules block these from room members: file sharing (ports 137,
  138, 139, 445), Remote Desktop (3389), remote management (135, 5985, 5986) and SSH (22). Games don't
  use these.

### Who can get into your room

- **The room code is the key.** Anyone who has it can get in while you have Burrow open, so share it
  like a house key. There's no separate password.
- Turn on **Ask before letting new friends in** (in your room) and newcomers wait until you click
  **Let in**. Each person sees their Burrow ID, so you can check it's really them.
- **Remove** takes someone out of your room. They can't come back with the code until you let them
  back in.

### What needs administrator rights, and why

Windows asks you once during setup, and again when the helper needs an update. Burrow uses those
rights to:

1. Install ZeroTier, but only if the installer carries ZeroTier's valid digital signature.
2. Add its firewall rules, which only apply to Burrow room addresses (`10.147.x.x`).
3. Install **Burrow Helper**, a small background service that runs with full system rights. Its
   only job is to name room networks "Burrow - room name" and mark them Private, so games can find
   each other. It only touches ZeroTier network adapters, only for networks using Burrow room
   addresses, and only for rooms listed in a single file. Only administrators can change its folder,
   except for that one file.

The Burrow app itself never runs as administrator.

### Updates

- Burrow checks GitHub for new versions. Nothing installs until you click.
- Every update must be signed with Burrow's private release key, which never leaves my PC and isn't
  on GitHub. Burrow checks the signature before installing and refuses any file that's unsigned,
  altered, or labelled with a different version than it was signed for.
- That check covers updates, not your first download. For that you're trusting GitHub's secure
  connection. Each release lists the SHA-256 fingerprint of `Burrow.exe`. You can compare it with
  `Get-FileHash Burrow.exe` in PowerShell.
- `Burrow.exe` isn't signed with a Windows code-signing certificate (they cost money), so Windows
  SmartScreen may warn you.
- If you downloaded Burrow 0.8.0 before December 21, 2026, download it again. The first upload
  didn't have the signature check.

### Inside the app window

- The interface is built into the exe. It can't open websites or run outside scripts: a strict
  security policy blocks them.
- Text from friends (names, games) is cleaned before it's shown.
- Microsoft's WebView2 loader is checked byte for byte against the copy built into Burrow before
  it's used.

### Known limits (not fixed yet)

- **Friend names aren't verified.** Someone already in your room could make themselves look like
  someone else in the friends list. People outside the room can't.
- **Other programs on your PC are reachable** by people in your room, apart from the blocked ports
  above.
- **Burrow's network security depends on ZeroTier.** Burrow doesn't add its own encryption.
- **No code-signing certificate** and **no independent audit**.
- **Google Fonts** sees your IP address when Burrow opens.

### Automatic checks

- Dependabot and a weekly [RustSec](https://rustsec.org/) audit check Burrow's Rust libraries for
  known security problems.
- Tests check that update signatures are verified and that tampered or relabelled files are
  rejected.

### Found a problem?

Please report it privately through
[Report a vulnerability](https://github.com/dawnsalazar/burrow/security/advisories/new)
rather than in a public issue. See [SECURITY.md](SECURITY.md).

*Last reviewed December 21, 2026, for Burrow 0.8.0.*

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
