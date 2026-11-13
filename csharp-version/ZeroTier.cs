using System.Net.Http.Headers;
using System.Text;
using System.Text.Json.Nodes;
using Microsoft.Win32;

namespace Burrow;

/// <summary>Talks to the local ZeroTier One service (the "engine") over its localhost JSON API.</summary>
internal sealed class ZeroTier : IDisposable
{
    private readonly HttpClient _http = new() { Timeout = TimeSpan.FromSeconds(5) };
    private string? _token;
    private int _port = 9993;

    public static bool IsInstalled =>
        Registry.LocalMachine.OpenSubKey(@"SYSTEM\CurrentControlSet\Services\ZeroTierOneService") != null;

    /// <summary>Finds an API token Burrow is allowed to read. False = the one-time elevated setup is needed.</summary>
    public bool LoadToken()
    {
        foreach (var path in new[] { Paths.Token, Paths.ZeroTierUiToken, Path.Combine(Paths.ZeroTierProgramData, "authtoken.secret") })
        {
            try
            {
                if (!File.Exists(path)) continue;
                string t = File.ReadAllText(path).Trim();
                if (t.Length == 0) continue;
                _token = t;
                try
                {
                    var portText = File.ReadAllText(Path.Combine(Paths.ZeroTierProgramData, "zerotier-one.port")).Trim();
                    if (int.TryParse(portText, out int port)) _port = port;
                }
                catch { /* default port */ }
                return true;
            }
            catch (UnauthorizedAccessException) { }
            catch (IOException) { }
        }
        _token = null;
        return false;
    }

    public bool HasToken => _token != null;

    private async Task<JsonNode?> SendAsync(HttpMethod method, string path, JsonNode? body = null)
    {
        if (_token == null) throw new InvalidOperationException("No ZeroTier token");
        using var req = new HttpRequestMessage(method, $"http://127.0.0.1:{_port}{path}");
        req.Headers.Add("X-ZT1-Auth", _token);
        if (body != null)
            req.Content = new StringContent(body.ToJsonString(), Encoding.UTF8, "application/json");
        else if (method == HttpMethod.Post)
            req.Content = new StringContent("{}", Encoding.UTF8, "application/json");
        using var res = await _http.SendAsync(req);
        string text = await res.Content.ReadAsStringAsync();
        if (!res.IsSuccessStatusCode)
            throw new HttpRequestException($"ZeroTier {method} {path} -> {(int)res.StatusCode}", null, res.StatusCode);
        return string.IsNullOrWhiteSpace(text) ? null : JsonNode.Parse(text);
    }

    public Task<JsonNode?> StatusAsync() => SendAsync(HttpMethod.Get, "/status");
    public Task<JsonNode?> NetworkAsync(string id) => SendAsync(HttpMethod.Get, $"/network/{id}");
    public Task<JsonNode?> JoinAsync(string id) => SendAsync(HttpMethod.Post, $"/network/{id}");
    public Task<JsonNode?> LeaveAsync(string id) => SendAsync(HttpMethod.Delete, $"/network/{id}");
    public Task<JsonNode?> PeersAsync() => SendAsync(HttpMethod.Get, "/peer");

    // ---- Built-in controller: this PC hosts the room's network itself, no account needed ----

    public async Task<string> CreateRoomNetworkAsync(string nodeAddress, string name, int subnet)
    {
        var cfg = new JsonObject
        {
            ["name"] = name,
            ["private"] = true,
            ["enableBroadcast"] = true,
            ["multicastLimit"] = 64,
            ["v4AssignMode"] = new JsonObject { ["zt"] = true },
            ["ipAssignmentPools"] = new JsonArray(new JsonObject
            {
                ["ipRangeStart"] = $"10.147.{subnet}.1",
                ["ipRangeEnd"] = $"10.147.{subnet}.254",
            }),
            ["routes"] = new JsonArray(new JsonObject { ["target"] = $"10.147.{subnet}.0/24", ["via"] = null }),
        };
        var net = await SendAsync(HttpMethod.Post, $"/controller/network/{nodeAddress}______", cfg);
        return net?["id"]?.GetValue<string>() ?? throw new InvalidOperationException("Engine did not return a network id");
    }

    public async Task<IReadOnlyList<string>> ControllerMembersAsync(string networkId)
    {
        var node = await SendAsync(HttpMethod.Get, $"/controller/network/{networkId}/member");
        return node is JsonObject obj ? obj.Select(kv => kv.Key).ToList() : [];
    }

    public async Task<bool> IsMemberAuthorizedAsync(string networkId, string memberId)
    {
        var m = await SendAsync(HttpMethod.Get, $"/controller/network/{networkId}/member/{memberId}");
        return m?["authorized"]?.GetValue<bool>() == true;
    }

    public Task AuthorizeMemberAsync(string networkId, string memberId) =>
        SendAsync(HttpMethod.Post, $"/controller/network/{networkId}/member/{memberId}",
            new JsonObject { ["authorized"] = true });

    public async Task<bool> ControllerHasNetworkAsync(string networkId)
    {
        try { await SendAsync(HttpMethod.Get, $"/controller/network/{networkId}"); return true; }
        catch (HttpRequestException) { return false; }
    }

    public Task DeleteRoomNetworkAsync(string networkId) =>
        SendAsync(HttpMethod.Delete, $"/controller/network/{networkId}");

    public void Dispose() => _http.Dispose();
}
