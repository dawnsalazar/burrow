//! Tiny presence protocol: each Burrow broadcasts who it is on the room's virtual LAN every couple
//! of seconds, so friends show up by name without any server.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const PORT: u16 = 47820;
const EXPIRY: Duration = Duration::from_secs(8);

#[derive(Clone, Serialize, Deserialize)]
pub struct Hello {
    pub v: u32,
    pub zt: String,
    pub name: String,
    pub status: String,
    pub game: Option<String>,
    pub room: String,
    /// Bunny avatar style and color ids (older Burrows don't send them).
    #[serde(default)]
    pub avatar: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub bg: String,
}

pub struct Presence {
    socket: Option<UdpSocket>,
    seen: Arc<Mutex<HashMap<String, (Hello, Instant, Ipv4Addr)>>>,
}

fn clip(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}

impl Presence {
    pub fn new() -> Self {
        Presence { socket: None, seen: Arc::new(Mutex::new(HashMap::new())) }
    }

    pub fn start(&mut self) {
        if self.socket.is_some() {
            return;
        }
        let Ok(sock) = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, PORT)) else { return };
        let _ = sock.set_broadcast(true);
        let Ok(reader) = sock.try_clone() else { return };
        let seen = self.seen.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 1024];
            loop {
                let Ok((n, from)) = reader.recv_from(&mut buf) else { continue };
                // Only Burrow room addresses count (rooms always use 10.147.x.x).
                let std::net::SocketAddr::V4(from) = from else { continue };
                let ip = *from.ip();
                if ip.octets()[0] != 10 || ip.octets()[1] != 147 {
                    continue;
                }
                let Ok(mut h) = serde_json::from_slice::<Hello>(&buf[..n]) else { continue };
                if h.v != 1 || h.zt.is_empty() || h.room.is_empty() || h.zt.len() > 16 || h.room.len() > 16 {
                    continue;
                }
                h.name = clip(&h.name, 20);
                if h.name.is_empty() {
                    h.name = "Friend".into();
                }
                h.status = if h.status == "away" { "away".into() } else { "online".into() };
                h.game = h.game.map(|g| clip(&g, 40));
                (h.avatar, h.color) = crate::core::bunny_or_default(&h.avatar, &h.color);
                h.bg = crate::core::bunny_bg_or_auto(&h.bg);
                // Keyed by the address it actually came from, so one member can't overwrite another's entry.
                let key = format!("{}/{}", h.room, ip);
                if let Ok(mut s) = seen.lock() {
                    s.insert(key, (h, Instant::now(), ip));
                }
            }
        });
        self.socket = Some(sock);
    }

    pub fn send(&self, hello: &Hello, broadcast: Ipv4Addr) {
        if let (Some(sock), Ok(data)) = (&self.socket, serde_json::to_vec(hello)) {
            let _ = sock.send_to(&data, SocketAddrV4::new(broadcast, PORT));
        }
    }

    /// Friends in `room`, counting only messages that came from inside the room's own /24 network
    /// (`my_ip` is this PC's address in the room), so other networks can't add people to it.
    pub fn friends_in(&self, room: &str, self_zt: &str, my_ip: Option<&str>) -> Vec<Hello> {
        let mut list = Vec::new();
        let Some(mine) = my_ip.and_then(|ip| ip.parse::<Ipv4Addr>().ok()) else { return list };
        let same_net = |ip: &Ipv4Addr| ip.octets()[..3] == mine.octets()[..3] && *ip != mine;
        if let Ok(mut seen) = self.seen.lock() {
            seen.retain(|_, (_, t, _)| t.elapsed() < EXPIRY);
            list.extend(
                seen.values().filter(|(h, _, ip)| h.room == room && h.zt != self_zt && same_net(ip)).map(|(h, _, _)| h.clone()),
            );
        }
        list.sort_by_key(|h| h.name.to_lowercase());
        list
    }
}
