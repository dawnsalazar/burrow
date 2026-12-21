# Security

Burrow is a free hobby project made by one person. **No one has professionally audited it.**
This page says plainly what Burrow does, what protects you, and what doesn't yet, so you can
decide for yourself.

**The short version:** Burrow is meant for playing with friends and family you trust. Don't use it
for rooms with strangers, or on a work or school computer.

## What Burrow knows and sends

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

## What being in a room means

- Everyone in a room is on a private network with your PC, as if you were on the same home Wi-Fi.
  That's what makes LAN games work. ZeroTier encrypts this traffic between PCs.
- It also means people in your room can reach programs on your PC that accept network connections,
  like game servers, media servers or developer tools.
- To limit that, Burrow's firewall rules block these from room members: file sharing (ports 137,
  138, 139, 445), Remote Desktop (3389), remote management (135, 5985, 5986) and SSH (22). Games don't
  use these.

## Who can get into your room

- **The room code is the key.** Anyone who has it can get in while you have Burrow open, so share it
  like a house key. There's no separate password.
- Turn on **Ask before letting new friends in** (in your room) and newcomers wait until you click
  **Let in**. Each person sees their Burrow ID, so you can check it's really them.
- **Remove** takes someone out of your room. They can't come back with the code until you let them
  back in.

## What needs administrator rights, and why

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

## Updates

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

## Inside the app window

- The interface is built into the exe. It can't open websites or run outside scripts: a strict
  security policy blocks them.
- Text from friends (names, games) is cleaned before it's shown.
- Microsoft's WebView2 loader is checked byte for byte against the copy built into Burrow before
  it's used.

## Known limits (not fixed yet)

- **Friend names aren't verified.** Someone already in your room could make themselves look like
  someone else in the friends list. People outside the room can't.
- **Other programs on your PC are reachable** by people in your room, apart from the blocked ports
  above.
- **Burrow's network security depends on ZeroTier.** Burrow doesn't add its own encryption.
- **No code-signing certificate** and **no independent audit**.
- **Google Fonts** sees your IP address when Burrow opens.

## Automatic checks

- Dependabot and a weekly [RustSec](https://rustsec.org/) audit check Burrow's Rust libraries for
  known security problems.
- Tests check that update signatures are verified and that tampered or relabelled files are
  rejected.

## Reporting a problem

Please report security problems privately through
[Report a vulnerability](https://github.com/dawnsalazar/burrow/security/advisories/new)
(the repository's **Security** tab). Don't open a public issue for them.

Helpful details:

- what an attacker could do, and what they'd need first (for example: be in your room, or be on your PC)
- steps to reproduce it
- your Burrow version (shown under **Profile**)

Burrow is maintained by one person in their spare time. I'll reply as soon as I can, fix confirmed
problems in a signed update, and credit you if you'd like.

## Supported versions

Only the latest release gets security fixes.

*Last reviewed December 21, 2026, for Burrow 0.8.0.*
