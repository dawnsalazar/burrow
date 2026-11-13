using System.Collections.Concurrent;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Text.Json;

namespace Burrow;

/// <summary>A friend's "hello" as broadcast on the room's virtual LAN every couple of seconds.</summary>
internal sealed record Hello(int V, string Zt, string Name, string Status, string? Game, string Room);

/// <summary>
/// Tiny presence protocol: each Burrow broadcasts who it is on the room's virtual LAN, so
/// friends show up by name without any server.
/// </summary>
internal sealed class Presence : IDisposable
{
    public const int Port = 47820;
    private static readonly TimeSpan Expiry = TimeSpan.FromSeconds(8);
    private static readonly JsonSerializerOptions Json = new() { PropertyNamingPolicy = JsonNamingPolicy.CamelCase };

    private readonly ConcurrentDictionary<string, (Hello hello, DateTime seen)> _seen = new();
    private UdpClient? _udp;
    private CancellationTokenSource? _cts;

    public bool Running => _udp != null;

    public void Start()
    {
        if (_udp != null) return;
        var udp = new UdpClient(AddressFamily.InterNetwork);
        udp.Client.SetSocketOption(SocketOptionLevel.Socket, SocketOptionName.ReuseAddress, true);
        udp.EnableBroadcast = true;
        udp.Client.Bind(new IPEndPoint(IPAddress.Any, Port));
        _udp = udp;
        _cts = new CancellationTokenSource();
        _ = ReceiveLoop(udp, _cts.Token);
    }

    private async Task ReceiveLoop(UdpClient udp, CancellationToken ct)
    {
        while (!ct.IsCancellationRequested)
        {
            try
            {
                var r = await udp.ReceiveAsync(ct);
                if (r.Buffer.Length > 1024) continue;
                var h = JsonSerializer.Deserialize<Hello>(r.Buffer, Json);
                if (h == null || h.V != 1 || string.IsNullOrEmpty(h.Zt) || string.IsNullOrEmpty(h.Room)) continue;
                h = h with
                {
                    Name = Clip(h.Name, 20) is { Length: > 0 } n ? n : "Friend",
                    Status = h.Status is "away" ? "away" : "online",
                    Game = h.Game == null ? null : Clip(h.Game, 40),
                };
                _seen[$"{h.Room}/{h.Zt}"] = (h, DateTime.UtcNow);
            }
            catch (OperationCanceledException) { break; }
            catch (ObjectDisposedException) { break; }
            catch { /* ignore malformed packets */ }
        }
    }

    private static string Clip(string? s, int max)
    {
        s = (s ?? "").Trim();
        return s.Length > max ? s[..max] : s;
    }

    public async Task SendAsync(Hello hello, IPAddress broadcast)
    {
        if (_udp == null) return;
        byte[] data = JsonSerializer.SerializeToUtf8Bytes(hello, Json);
        try { await _udp.SendAsync(data, data.Length, new IPEndPoint(broadcast, Port)); }
        catch { /* adapter may not be up yet */ }
    }

    public List<Hello> FriendsIn(string room, string selfZt)
    {
        var now = DateTime.UtcNow;
        var list = new List<Hello>();
        foreach (var (key, v) in _seen)
        {
            if (now - v.seen > Expiry) { _seen.TryRemove(key, out _); continue; }
            if (v.hello.Room == room && v.hello.Zt != selfZt) list.Add(v.hello);
        }
        return list.OrderBy(h => h.Name, StringComparer.OrdinalIgnoreCase).ToList();
    }

    public void Dispose()
    {
        _cts?.Cancel();
        _udp?.Dispose();
        _udp = null;
    }
}
