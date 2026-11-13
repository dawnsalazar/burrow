using System.Net;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace Burrow;

/// <summary>Everything Burrow knows and does. The window only renders Snapshot() and forwards clicks here.</summary>
internal sealed class AppCore : IDisposable
{
    public Settings S { get; } = Settings.Load();
    private readonly ZeroTier _zt = new();
    private readonly Presence _presence = new();

    public Action<string, string>? Notify; // (title, text) when a friend hops in
    public Func<bool>? WindowIsActive;

    private string? _node;           // this PC's ZeroTier address
    private bool _engineUp;          // service answered
    private bool _internetOnline;    // service reports it can reach the ZeroTier roots
    private string? _busy;           // friendly text while a long task runs

    // Live info about the current room
    private string _joinState = "none";
    private DateTime _joinStarted;
    private string? _myIp;
    private IPAddress? _broadcast;
    private string? _netName;
    private bool? _netPrivate;
    private DateTime _netCheckAt = DateTime.MinValue;
    private readonly Dictionary<string, (int latency, bool direct)> _peers = new();
    private readonly HashSet<string> _authorized = new();
    private readonly HashSet<string> _seenFriends = new();
    private bool _ticking;

    public AppCore()
    {
        _zt.LoadToken();
        if (S.EngineSetupDone && _zt.HasToken) TryStartPresence();
    }

    private void TryStartPresence()
    {
        try { _presence.Start(); } catch { /* port busy: friends list falls back to engine peers */ }
    }

    // ------------------------------------------------------------------ periodic work

    public async Task TickAsync()
    {
        if (_ticking) return;
        _ticking = true;
        try
        {
            if (!_zt.HasToken) _zt.LoadToken();
            if (!_zt.HasToken) { _engineUp = false; return; }

            try
            {
                var st = await _zt.StatusAsync();
                _node = st?["address"]?.GetValue<string>();
                _internetOnline = st?["online"]?.GetValue<bool>() == true;
                _engineUp = true;
            }
            catch { _engineUp = false; return; }

            await AuthorizeFriendsInHostedRoomsAsync();
            await RefreshPeersAsync();
            await RefreshCurrentRoomAsync();
        }
        finally { _ticking = false; }
    }

    /// <summary>Rooms this PC hosts: anyone who has the code gets let in automatically.</summary>
    private async Task AuthorizeFriendsInHostedRoomsAsync()
    {
        foreach (var room in S.Rooms.Where(r => r.IsHost))
        {
            try
            {
                foreach (var member in await _zt.ControllerMembersAsync(room.Id))
                {
                    string key = room.Id + "/" + member;
                    if (_authorized.Contains(key)) continue;
                    if (!await _zt.IsMemberAuthorizedAsync(room.Id, member))
                        await _zt.AuthorizeMemberAsync(room.Id, member);
                    _authorized.Add(key);
                }
            }
            catch { /* try again next tick */ }
        }
    }

    private async Task RefreshPeersAsync()
    {
        _peers.Clear();
        try
        {
            if (await _zt.PeersAsync() is not JsonArray arr) return;
            foreach (var p in arr)
            {
                string? addr = p?["address"]?.GetValue<string>();
                if (addr == null) continue;
                int latency = p?["latency"]?.GetValue<int>() ?? -1;
                bool direct = p?["paths"] is JsonArray paths && paths.Any(x =>
                    x?["active"]?.GetValue<bool>() == true && x?["expired"]?.GetValue<bool>() != true);
                _peers[addr] = (latency, direct);
            }
        }
        catch { }
    }

    private async Task RefreshCurrentRoomAsync()
    {
        string? id = S.CurrentRoom;
        if (id == null) { _joinState = "none"; _myIp = null; return; }

        JsonNode? net;
        try { net = await _zt.NetworkAsync(id); }
        catch (HttpRequestException ex) when (ex.StatusCode == HttpStatusCode.NotFound)
        {
            try { await _zt.JoinAsync(id); } catch { }
            _joinState = "joining";
            return;
        }
        catch { return; }

        string status = net?["status"]?.GetValue<string>() ?? "";
        _netName = net?["name"]?.GetValue<string>();
        _joinState = status switch
        {
            "OK" => "ok",
            "ACCESS_DENIED" => "denied",
            "NOT_FOUND" => "notfound",
            "REQUESTING_CONFIGURATION" when DateTime.UtcNow - _joinStarted > TimeSpan.FromSeconds(25) => "slow",
            "REQUESTING_CONFIGURATION" => "joining",
            _ => "error",
        };

        var room = S.Rooms.FirstOrDefault(r => r.Id == id);
        if (room != null && !room.IsHost && !string.IsNullOrWhiteSpace(_netName) && room.Name != _netName)
        {
            room.Name = _netName!;
            S.Save();
        }

        _myIp = null; _broadcast = null;
        if (net?["assignedAddresses"] is JsonArray addrs)
        {
            foreach (var a in addrs)
            {
                var s = a?.GetValue<string>();
                if (s == null || !s.Contains('.')) continue;
                var parts = s.Split('/');
                if (!IPAddress.TryParse(parts[0], out var ip)) continue;
                int prefix = parts.Length > 1 && int.TryParse(parts[1], out var pf) ? pf : 24;
                _myIp = parts[0];
                _broadcast = Broadcast(ip, prefix);
                break;
            }
        }

        if (_joinState == "ok")
        {
            if (DateTime.UtcNow > _netCheckAt)
            {
                _netPrivate = NativeBridge.IsRoomNetworkPrivate(id);
                _netCheckAt = DateTime.UtcNow.AddSeconds(10);
            }
            if (_broadcast != null && _node != null && S.Profile.Status != "invisible")
            {
                var game = Games.Detect();
                await _presence.SendAsync(new Hello(1, _node, S.Profile.Name, S.Profile.Status, game?.Name, id), _broadcast);
            }
            NotifyNewFriends(id);
        }
    }

    private void NotifyNewFriends(string room)
    {
        if (_node == null) return;
        foreach (var f in _presence.FriendsIn(room, _node))
        {
            if (_seenFriends.Add(room + "/" + f.Zt) && S.Profile.Notify && WindowIsActive?.Invoke() != true)
                Notify?.Invoke($"{f.Name} hopped in!", "They just joined your room in Burrow.");
        }
    }

    private static IPAddress Broadcast(IPAddress ip, int prefix)
    {
        uint addr = BitConverter.ToUInt32(ip.GetAddressBytes().Reverse().ToArray(), 0);
        uint mask = prefix == 0 ? 0 : uint.MaxValue << (32 - prefix);
        uint b = addr | ~mask;
        return new IPAddress(BitConverter.GetBytes(b).Reverse().ToArray());
    }

    // ------------------------------------------------------------------ state for the UI

    private static readonly string[] AvatarColors = ["#FFD9C7", "#D4F0FF", "#DDF5EA", "#FFE9A8", "#E3DBFF", "#FFD6E8"];

    public static string FormatCode(string id) =>
        string.Join("-", Enumerable.Range(0, 4).Select(i => id.Substring(i * 4, 4))).ToUpperInvariant();

    public JsonObject Snapshot()
    {
        var p = S.Profile;
        var rooms = new JsonArray();
        foreach (var r in S.Rooms.OrderByDescending(r => r.LastUsed))
            rooms.Add(new JsonObject { ["id"] = r.Id, ["name"] = r.Name, ["code"] = FormatCode(r.Id), ["isHost"] = r.IsHost });

        JsonObject? room = null;
        var cur = S.Rooms.FirstOrDefault(r => r.Id == S.CurrentRoom);
        if (cur != null)
        {
            var friends = new JsonArray();
            if (_node != null)
            {
                foreach (var f in _presence.FriendsIn(cur.Id, _node))
                {
                    _peers.TryGetValue(f.Zt, out var peer);
                    bool known = _peers.ContainsKey(f.Zt);
                    string kind = !known || peer.latency < 0 ? "wait" : peer.direct ? "direct" : "relay";
                    string text = kind switch
                    {
                        "direct" => $"Direct · {peer.latency} ms",
                        "relay" => $"Relayed · {peer.latency} ms",
                        _ => "Connecting…",
                    };
                    friends.Add(new JsonObject
                    {
                        ["name"] = f.Name,
                        ["initial"] = f.Name[..1].ToUpperInvariant(),
                        ["color"] = AvatarColors[(int)((uint)StableHash(f.Zt) % AvatarColors.Length)],
                        ["activity"] = f.Game != null ? $"Playing {f.Game}" : f.Status == "away" ? "Away" : "In the lobby",
                        ["kind"] = kind,
                        ["statusText"] = text,
                    });
                }
            }
            var game = _joinState == "ok" ? Games.Detect() : null;
            room = new JsonObject
            {
                ["id"] = cur.Id,
                ["name"] = cur.Name,
                ["code"] = FormatCode(cur.Id),
                ["isHost"] = cur.IsHost,
                ["state"] = _joinState,
                ["ip"] = _myIp,
                ["friends"] = friends,
                ["game"] = game == null ? null : new JsonObject { ["name"] = game.Name, ["tip"] = game.Tip },
                ["netPrivate"] = _netPrivate,
            };
        }

        return new JsonObject
        {
            ["needsName"] = string.IsNullOrWhiteSpace(p.Name),
            ["engine"] = new JsonObject
            {
                ["installed"] = ZeroTier.IsInstalled,
                ["setupDone"] = S.EngineSetupDone && _zt.HasToken,
                ["running"] = _engineUp,
                ["online"] = _internetOnline,
            },
            ["busy"] = _busy,
            ["profile"] = new JsonObject
            {
                ["name"] = p.Name, ["status"] = p.Status, ["startup"] = p.Startup, ["notify"] = p.Notify, ["dark"] = p.Dark,
            },
            ["rooms"] = rooms,
            ["room"] = room,
        };
    }

    private static int StableHash(string s)
    {
        unchecked
        {
            int h = 17;
            foreach (char c in s) h = h * 31 + c;
            return h;
        }
    }

    // ------------------------------------------------------------------ commands from the UI

    public async Task<JsonNode?> HandleAsync(string cmd, JsonNode? a)
    {
        switch (cmd)
        {
            case "saveProfile":
            {
                string name = (a?["name"]?.GetValue<string>() ?? "").Trim();
                if (name.Length < 2 || name.Length > 20) throw new UserError("Pick a name with 2 to 20 characters.");
                S.Profile.Name = name;
                if (a?["status"]?.GetValue<string>() is "online" or "away" or "invisible")
                    S.Profile.Status = a!["status"]!.GetValue<string>();
                if (a?["startup"] is JsonNode su) { S.Profile.Startup = su.GetValue<bool>(); Startup.Apply(S.Profile.Startup); }
                if (a?["notify"] is JsonNode nt) S.Profile.Notify = nt.GetValue<bool>();
                S.Save();
                return null;
            }
            case "setDark":
                S.Profile.Dark = a?["dark"]?.GetValue<bool>() == true;
                S.Save();
                return null;
            case "setupEngine":
                await SetupEngineAsync();
                return null;
            case "createRoom":
                return await CreateRoomAsync();
            case "joinRoom":
                return await JoinRoomAsync(a?["code"]?.GetValue<string>() ?? "");
            case "openRoom":
                return await OpenRoomAsync(a?["id"]?.GetValue<string>() ?? "");
            case "leaveRoom":
                await LeaveCurrentAsync();
                return null;
            case "forgetRoom":
                await ForgetRoomAsync(a?["id"]?.GetValue<string>() ?? "");
                return null;
            case "fixNetwork":
                return await FixNetworkAsync();
            default:
                throw new UserError("Burrow didn't understand that.");
        }
    }

    private async Task SetupEngineAsync()
    {
        try
        {
            string? msi = null;
            if (!ZeroTier.IsInstalled)
            {
                _busy = "Downloading the network engine…";
                Directory.CreateDirectory(Paths.Downloads);
                msi = Path.Combine(Paths.Downloads, "ZeroTierOne.msi");
                using var http = new HttpClient { Timeout = TimeSpan.FromMinutes(5) };
                await using (var src = await http.GetStreamAsync("https://download.zerotier.com/dist/ZeroTier%20One.msi"))
                await using (var dst = File.Create(msi))
                    await src.CopyToAsync(dst);
            }

            _busy = "Waiting for Windows to say it's okay…";
            int? code = msi == null
                ? await Helper.RunElevatedAsync("setup", Paths.Token)
                : await Helper.RunElevatedAsync("setup", Paths.Token, msi);

            switch (code)
            {
                case null: throw new UserError("Windows needs your OK to set up the network. Try again and pick Yes.");
                case Helper.BadSignature: throw new UserError("The download didn't look right, so Burrow stopped for safety. Try again in a bit.");
                case Helper.TokenTimeout: throw new UserError("The network engine is taking a while to start. Give it a minute and try again.");
                case not Helper.Ok: throw new UserError("Setup didn't finish. Try again, or restart your PC if it keeps happening.");
            }

            _busy = "Almost there…";
            if (!_zt.LoadToken()) throw new UserError("Setup finished but Burrow can't talk to the engine yet. Try again.");
            S.EngineSetupDone = true;
            S.Save();
            TryStartPresence();
            await TickAsync();
        }
        catch (HttpRequestException)
        {
            throw new UserError("Couldn't download the network engine. Check your internet and try again.");
        }
        finally { _busy = null; }
    }

    private async Task<JsonNode?> CreateRoomAsync()
    {
        await TickAsync();
        if (_node == null) throw new UserError("The network engine isn't running. Try the check-up.");
        string name = $"{S.Profile.Name}’s room";
        int subnet = Random.Shared.Next(1, 255);
        string id = await _zt.CreateRoomNetworkAsync(_node, name, subnet);
        await _zt.AuthorizeMemberAsync(id, _node);
        S.Rooms.Add(new RoomInfo { Id = id, Name = name, IsHost = true, LastUsed = DateTime.UtcNow });
        return await EnterAsync(id);
    }

    public static string? NormalizeCode(string code)
    {
        string hex = Regex.Replace(code.ToLowerInvariant(), "[^0-9a-f]", "");
        return hex.Length == 16 ? hex : null;
    }

    private async Task<JsonNode?> JoinRoomAsync(string code)
    {
        string id = NormalizeCode(code) ?? throw new UserError("Room codes look like D0AA-9ECA-277A-02F0. Check it and try again.");
        if (S.Rooms.All(r => r.Id != id))
        {
            bool hostedHere = _node != null && id.StartsWith(_node, StringComparison.Ordinal) && await _zt.ControllerHasNetworkAsync(id);
            S.Rooms.Add(new RoomInfo { Id = id, Name = "Friend’s room", IsHost = hostedHere, LastUsed = DateTime.UtcNow });
        }
        return await EnterAsync(id);
    }

    private async Task<JsonNode?> OpenRoomAsync(string id)
    {
        if (S.Rooms.All(r => r.Id != id)) throw new UserError("That room isn't in your list anymore.");
        return await EnterAsync(id);
    }

    private async Task<JsonNode?> EnterAsync(string id)
    {
        if (S.CurrentRoom != null && S.CurrentRoom != id) await LeaveCurrentAsync();
        var room = S.Rooms.First(r => r.Id == id);
        room.LastUsed = DateTime.UtcNow;
        S.CurrentRoom = id;
        S.Save();
        _joinState = "joining";
        _joinStarted = DateTime.UtcNow;
        _netPrivate = null;
        _netCheckAt = DateTime.MinValue;
        await _zt.JoinAsync(id);
        return null;
    }

    private async Task LeaveCurrentAsync()
    {
        string? id = S.CurrentRoom;
        S.CurrentRoom = null;
        S.Save();
        _joinState = "none";
        _myIp = null;
        if (id != null) { try { await _zt.LeaveAsync(id); } catch { } }
    }

    private async Task ForgetRoomAsync(string id)
    {
        var room = S.Rooms.FirstOrDefault(r => r.Id == id);
        if (room == null) return;
        if (S.CurrentRoom == id) await LeaveCurrentAsync();
        if (room.IsHost) { try { await _zt.DeleteRoomNetworkAsync(id); } catch { } }
        S.Rooms.Remove(room);
        S.Save();
    }

    private async Task<JsonNode?> FixNetworkAsync()
    {
        string id = S.CurrentRoom ?? throw new UserError("Join a room first.");
        int? code = await Helper.RunElevatedAsync("fixnet", id);
        if (code == null) throw new UserError("Windows needs your OK for this fix. Try again and pick Yes.");
        if (code != Helper.Ok) throw new UserError("Windows didn't accept the change. Try again in a few seconds.");
        _netPrivate = NativeBridge.IsRoomNetworkPrivate(id);
        _netCheckAt = DateTime.UtcNow.AddSeconds(10);
        return null;
    }

    public void Dispose()
    {
        _presence.Dispose();
        _zt.Dispose();
    }
}

/// <summary>An error whose message is friendly enough to show the user as-is.</summary>
internal sealed class UserError(string message) : Exception(message);
