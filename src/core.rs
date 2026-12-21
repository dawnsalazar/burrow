//! Everything Burrow knows and does. The window only renders `snapshot()` and forwards clicks here.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::presence::{Hello, Presence};
use crate::zt::{ZeroTier, ZtError};
use crate::{games, helper, sys};

// ---------------------------------------------------------------- settings on disk

// PascalCase keeps settings saved by the first (C#) build readable.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Profile {
    pub name: String,
    pub status: String, // online | away | invisible
    pub startup: bool,
    pub notify: bool,
    /// "system" (follow Windows), "light" or "dark".
    pub theme: String,
    /// Bunny avatar: one of BUNNY_STYLES, in one of BUNNY_COLORS.
    pub avatar: String,
    pub color: String,
    /// Badge background behind the bunny: one of BUNNY_BGS, or "" to match the bunny color.
    pub bg: String,
}

pub const BUNNY_BGS: &[&str] = &["lilac", "blush", "apricot", "lemon", "mint", "sky", "cloud", "night"];

pub fn bunny_bg_or_auto(bg: &str) -> String {
    if BUNNY_BGS.contains(&bg) { bg.to_string() } else { String::new() }
}

pub const BUNNY_STYLES: &[&str] = &["classic", "floppy", "sleepy", "bow", "shades", "blush"];
pub const BUNNY_COLORS: &[&str] = &["grape", "peach", "mint", "sky", "butter", "rose", "cocoa", "snow"];

/// Keeps avatar ids from the network or disk to the known set.
pub fn bunny_or_default(style: &str, color: &str) -> (String, String) {
    let s = if BUNNY_STYLES.contains(&style) { style } else { BUNNY_STYLES[0] };
    let c = if BUNNY_COLORS.contains(&color) { color } else { BUNNY_COLORS[0] };
    (s.to_string(), c.to_string())
}

impl Default for Profile {
    fn default() -> Self {
        Profile {
            name: String::new(),
            status: "online".into(),
            startup: false,
            notify: true,
            theme: "system".into(),
            avatar: "classic".into(),
            color: "grape".into(),
            bg: String::new(),
        }
    }
}

impl Profile {
    pub fn is_dark(&self) -> bool {
        match self.theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => sys::windows_uses_dark_theme(),
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "PascalCase")]
pub struct RoomInfo {
    pub id: String,
    pub name: String,
    pub is_host: bool,
    #[serde(deserialize_with = "lenient_u64")]
    pub last_used: u64,
    /// Your own name for a friend's room (only you see it). Empty = use the host's name.
    pub nickname: String,
    /// Host only: new friends wait until the host lets them in (off = anyone with the code gets in).
    pub ask_first: bool,
    /// Host only: ZeroTier ids of people removed from the room. They stay out until let back in.
    pub blocked: Vec<String>,
}

impl RoomInfo {
    /// What this PC shows for the room: your nickname for it, else the host's name.
    pub fn display_name(&self) -> &str {
        if self.nickname.trim().is_empty() { &self.name } else { &self.nickname }
    }
}

/// Older settings stored a date string here; anything that isn't a number becomes 0.
fn lenient_u64<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    Ok(Value::deserialize(d)?.as_u64().unwrap_or(0))
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "PascalCase")]
pub struct Settings {
    pub profile: Profile,
    pub engine_setup_done: bool,
    /// The exe the firewall rules were made for. If Burrow moves, setup runs again.
    pub setup_exe: String,
    pub rooms: Vec<RoomInfo>,
    pub current_room: Option<String>,
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Settings {
    fn path() -> std::path::PathBuf {
        sys::app_dir().join("settings.json")
    }
    pub fn load() -> Settings {
        std::fs::read(Self::path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        let _ = std::fs::create_dir_all(sys::app_dir());
        let tmp = Self::path().with_extension("tmp");
        if let Ok(text) = serde_json::to_vec_pretty(self) {
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, Self::path());
            }
        }
        // Tell the Burrow Helper service which networks are Burrow rooms.
        crate::service::publish_rooms(&self.rooms.iter().map(|r| r.id.clone()).collect::<Vec<_>>());
    }
}

// ---------------------------------------------------------------- core state

/// A failure with a message friendly enough to show the user as-is.
pub struct UserError(pub String);
fn err<T>(msg: &str) -> Result<T, UserError> {
    Err(UserError(msg.to_string()))
}

pub struct Core {
    pub s: Settings,
    zt: ZeroTier,
    presence: Presence,
    node: Option<String>,
    engine_up: bool,
    internet: bool,
    pub busy: Option<String>,

    join_state: &'static str,
    join_started: Instant,
    my_ip: Option<String>,
    broadcast: Option<Ipv4Addr>,
    net_private: Option<bool>,
    room_mac: Option<String>,
    adapter_name: Option<String>,
    net_check_at: Instant,
    peers: HashMap<String, (i64, bool)>,
    authorized: HashSet<String>,
    /// Hosted room id -> people waiting to be let in ("ask first" rooms).
    waiting: HashMap<String, Vec<String>>,
    seen_friends: HashSet<String>,
    /// Friend names that just hopped in, for a heads-up. Drained by the window.
    pub new_friends: Vec<String>,
}

const AVATAR_COLORS: [&str; 6] = ["#FFD9C7", "#D4F0FF", "#DDF5EA", "#FFE9A8", "#E3DBFF", "#FFD6E8"];

pub fn format_code(id: &str) -> String {
    id.as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).to_uppercase()).collect::<Vec<_>>().join("-")
}

/// A ZeroTier node id: 10 lowercase hex characters.
fn valid_node(n: &str) -> bool {
    n.len() == 10 && n.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

pub fn normalize_code(code: &str) -> Option<String> {
    let hex: String = code.to_lowercase().chars().filter(|c| c.is_ascii_hexdigit()).collect();
    (hex.len() == 16).then_some(hex)
}

fn broadcast_of(ip: Ipv4Addr, prefix: u32) -> Ipv4Addr {
    let mask = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix.min(32)) };
    Ipv4Addr::from(u32::from(ip) | !mask)
}

impl Core {
    pub fn new() -> Self {
        let mut c = Core {
            s: Settings::load(),
            zt: ZeroTier::new(),
            presence: Presence::new(),
            node: None,
            engine_up: false,
            internet: false,
            busy: None,
            join_state: "none",
            join_started: Instant::now(),
            my_ip: None,
            broadcast: None,
            net_private: None,
            room_mac: None,
            adapter_name: None,
            net_check_at: Instant::now(),
            peers: HashMap::new(),
            authorized: HashSet::new(),
            waiting: HashMap::new(),
            seen_friends: HashSet::new(),
            new_friends: Vec::new(),
        };
        // "Show me as" (away/invisible) was removed: everyone is simply online.
        c.s.profile.status = "online".into();
        if c.s.setup_exe != sys::exe_path().to_string_lossy() {
            c.s.engine_setup_done = false;
        }
        if c.s.engine_setup_done && c.zt.has_token() {
            c.presence.start();
        }
        c
    }

    pub fn in_room(&self) -> bool {
        self.s.current_room.is_some()
    }

    // ------------------------------------------------------------ periodic work

    pub fn tick(&mut self) {
        if !self.zt.has_token() && !self.zt.load_token() {
            self.engine_up = false;
            return;
        }
        match self.zt.status() {
            Ok(st) => {
                self.node = st["address"].as_str().map(str::to_string);
                self.internet = st["online"].as_bool() == Some(true);
                self.engine_up = true;
            }
            Err(_) => {
                self.engine_up = false;
                return;
            }
        }
        self.authorize_friends_in_hosted_rooms();
        self.refresh_peers();
        self.refresh_current_room();
    }

    /// Rooms this PC hosts. Anyone with the code gets in automatically, unless the host turned on
    /// "ask first" (then they wait in `waiting` until let in) or removed them (they stay out).
    fn authorize_friends_in_hosted_rooms(&mut self) {
        let me = self.node.clone().unwrap_or_default();
        let hosted: Vec<RoomInfo> = self.s.rooms.iter().filter(|r| r.is_host).cloned().collect();
        let mut waiting = HashMap::new();
        for room in hosted {
            let id = room.id.clone();
            let Ok(members) = self.zt.controller_members(&id) else { continue };
            let mut queue = Vec::new();
            for m in members.into_iter().filter(|m| *m != me && valid_node(m)) {
                let key = format!("{id}/{m}");
                if room.blocked.contains(&m) {
                    if self.authorized.remove(&key) || self.zt.member_authorized(&id, &m).unwrap_or(false) {
                        let _ = self.zt.set_authorized(&id, &m, false);
                    }
                    continue;
                }
                if self.authorized.contains(&key) {
                    continue;
                }
                match self.zt.member_authorized(&id, &m) {
                    Ok(true) => {
                        self.authorized.insert(key);
                    }
                    Ok(false) if room.ask_first => queue.push(m),
                    Ok(false) => {
                        if self.zt.set_authorized(&id, &m, true).is_ok() {
                            self.authorized.insert(key);
                        }
                    }
                    Err(_) => {}
                }
            }
            if !queue.is_empty() {
                waiting.insert(id, queue);
            }
        }
        self.waiting = waiting;
    }

    /// Host: let a waiting (or removed) person into the room.
    pub fn let_in(&mut self, id: &str, node: &str) -> Result<(), UserError> {
        let Some(room) = self.s.rooms.iter_mut().find(|r| r.id == id && r.is_host) else {
            return err("Only the host can do that.");
        };
        if !valid_node(node) {
            return err("That person isn't in this room anymore.");
        }
        room.blocked.retain(|b| b != node);
        self.s.save();
        self.zt
            .set_authorized(id, node, true)
            .map_err(|_| UserError("Couldn't let them in. Is the network engine running?".into()))?;
        self.authorized.insert(format!("{id}/{node}"));
        if let Some(q) = self.waiting.get_mut(id) {
            q.retain(|m| m != node);
        }
        Ok(())
    }

    /// Host: take someone out of the room. They can't come back with the code until let back in.
    pub fn remove_member(&mut self, id: &str, node: &str) -> Result<(), UserError> {
        let Some(room) = self.s.rooms.iter_mut().find(|r| r.id == id && r.is_host) else {
            return err("Only the host can do that.");
        };
        if !valid_node(node) || Some(node) == self.node.as_deref() {
            return err("That person isn't in this room anymore.");
        }
        if !room.blocked.iter().any(|b| b == node) {
            room.blocked.push(node.to_string());
        }
        self.s.save();
        self.authorized.remove(&format!("{id}/{node}"));
        if let Some(q) = self.waiting.get_mut(id) {
            q.retain(|m| m != node);
        }
        self.zt
            .set_authorized(id, node, false)
            .map_err(|_| UserError("Couldn't remove them. Is the network engine running?".into()))?;
        Ok(())
    }

    /// Host: turn "ask before letting new friends in" on or off.
    pub fn set_ask_first(&mut self, id: &str, on: bool) -> Result<(), UserError> {
        let Some(room) = self.s.rooms.iter_mut().find(|r| r.id == id && r.is_host) else {
            return err("Only the host can do that.");
        };
        room.ask_first = on;
        self.s.save();
        Ok(())
    }

    fn refresh_peers(&mut self) {
        self.peers.clear();
        let Ok(Value::Array(list)) = self.zt.peers() else { return };
        for p in list {
            let Some(addr) = p["address"].as_str() else { continue };
            let latency = p["latency"].as_i64().unwrap_or(-1);
            let direct = p["paths"].as_array().is_some_and(|paths| {
                paths.iter().any(|x| x["active"].as_bool() == Some(true) && x["expired"].as_bool() != Some(true))
            });
            self.peers.insert(addr.to_string(), (latency, direct));
        }
    }

    fn refresh_current_room(&mut self) {
        let Some(id) = self.s.current_room.clone() else {
            self.join_state = "none";
            self.my_ip = None;
            return;
        };
        let net = match self.zt.network(&id) {
            Ok(n) => n,
            Err(ZtError::Status(404)) => {
                let _ = self.zt.join(&id);
                self.join_state = "joining";
                return;
            }
            Err(_) => return,
        };

        let status = net["status"].as_str().unwrap_or("");
        self.join_state = match status {
            "OK" => "ok",
            "ACCESS_DENIED" => "denied",
            "NOT_FOUND" => "notfound",
            "REQUESTING_CONFIGURATION" if self.join_started.elapsed() > Duration::from_secs(25) => "slow",
            "REQUESTING_CONFIGURATION" => "joining",
            _ => "error",
        };

        // Friends see the name the host gave the room.
        if let Some(name) = net["name"].as_str().filter(|n| !n.trim().is_empty()) {
            if let Some(room) = self.s.rooms.iter_mut().find(|r| r.id == id && !r.is_host) {
                if room.name != name {
                    room.name = name.to_string();
                    self.s.save();
                }
            }
        }

        self.my_ip = None;
        self.broadcast = None;
        if let Some(addrs) = net["assignedAddresses"].as_array() {
            for a in addrs.iter().filter_map(Value::as_str) {
                let mut parts = a.split('/');
                let Some(Ok(ip)) = parts.next().map(str::parse::<Ipv4Addr>) else { continue };
                let prefix = parts.next().and_then(|p| p.parse().ok()).unwrap_or(24);
                self.my_ip = Some(ip.to_string());
                self.broadcast = Some(broadcast_of(ip, prefix));
                break;
            }
        }

        // ZeroTier reports "7e:1a:...", Windows wants "7E-1A-...".
        self.room_mac = net["mac"].as_str().map(|m| m.replace(':', "-").to_uppercase()).filter(|m| sys::valid_mac(m));

        if self.join_state == "ok" {
            if Instant::now() >= self.net_check_at {
                if let Some(mac) = &self.room_mac {
                    (self.net_private, self.adapter_name) = sys::room_adapter_state(mac);
                }
                self.net_check_at = Instant::now() + Duration::from_secs(10);
            }
            if let (Some(b), Some(node)) = (self.broadcast, self.node.clone()) {
                if self.s.profile.status != "invisible" {
                    let hello = Hello {
                        v: 1,
                        zt: node,
                        name: self.s.profile.name.clone(),
                        status: self.s.profile.status.clone(),
                        game: games::detect().map(|g| g.name.to_string()),
                        room: id.clone(),
                        avatar: self.s.profile.avatar.clone(),
                        color: self.s.profile.color.clone(),
                        bg: self.s.profile.bg.clone(),
                    };
                    self.presence.send(&hello, b);
                }
            }
            if let Some(node) = self.node.clone() {
                for f in self.presence.friends_in(&id, &node, self.my_ip.as_deref()) {
                    if self.seen_friends.insert(format!("{id}/{}", f.zt)) {
                        self.new_friends.push(f.name);
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------ state for the UI

    pub fn snapshot(&self) -> Value {
        let p = &self.s.profile;
        let mut rooms = self.s.rooms.clone();
        rooms.sort_by(|a, b| b.last_used.cmp(&a.last_used));
        let rooms: Vec<Value> = rooms
            .iter()
            .map(|r| json!({
                "id": r.id, "name": r.display_name(), "hostName": r.name, "nickname": r.nickname,
                "code": format_code(&r.id), "isHost": r.is_host,
            }))
            .collect();

        let room = self.s.current_room.as_ref().and_then(|id| self.s.rooms.iter().find(|r| &r.id == id)).map(|cur| {
            let mut friends = Vec::new();
            if let Some(node) = &self.node {
                for f in self.presence.friends_in(&cur.id, node, self.my_ip.as_deref()) {
                    let (kind, text) = match self.peers.get(&f.zt) {
                        Some(&(lat, true)) if lat >= 0 => ("direct", format!("Direct · {lat} ms")),
                        Some(&(lat, false)) if lat >= 0 => ("relay", format!("Relayed · {lat} ms")),
                        _ => ("wait", "Connecting…".to_string()),
                    };
                    let hash = f.zt.bytes().fold(17u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
                    let activity = match (&f.game, f.status.as_str()) {
                        (Some(g), _) => format!("Playing {g}"),
                        (None, "away") => "Away".to_string(),
                        _ => "In the lobby".to_string(),
                    };
                    let (avatar, color) = bunny_or_default(&f.avatar, &f.color);
                    friends.push(json!({
                        "avatar": avatar,
                        "bunnyColor": color,
                        "bunnyBg": bunny_bg_or_auto(&f.bg),
                        "node": if cur.is_host { f.zt.clone() } else { String::new() },
                        "name": f.name,
                        "initial": f.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default(),
                        "color": AVATAR_COLORS[(hash as usize) % AVATAR_COLORS.len()],
                        "activity": activity,
                        "kind": kind,
                        "statusText": text,
                    }));
                }
            }
            let game = if self.join_state == "ok" { games::detect() } else { None };
            let wanted = sys::adapter_name_for(&cur.name);
            let adapter_ok = self.adapter_name.as_ref().map(|n| n == &wanted || n.starts_with(&format!("{wanted} ")));
            json!({
                "adapterOk": adapter_ok,
                "adapterName": wanted,
                // With the helper installed, give it a moment to fix a fresh room before asking.
                "needsFix": self.join_state == "ok"
                    && (self.net_private == Some(false) || adapter_ok == Some(false))
                    && !(crate::service::installed() && self.join_started.elapsed() < Duration::from_secs(30)),
                "id": cur.id,
                "name": cur.display_name(),
                "code": format_code(&cur.id),
                "isHost": cur.is_host,
                "state": self.join_state,
                "ip": self.my_ip,
                "friends": friends,
                "game": game.map(|g| json!({ "name": g.name, "tip": g.tip })),
                "netPrivate": self.net_private,
                "askFirst": cur.ask_first,
                "waiting": if cur.is_host { self.waiting.get(&cur.id).cloned().unwrap_or_default() } else { Vec::new() },
                "removed": if cur.is_host { cur.blocked.clone() } else { Vec::new() },
                "myId": self.node,
            })
        });

        json!({
            "needsName": p.name.trim().is_empty(),
            "engine": {
                "installed": sys::engine_installed(),
                "setupDone": self.s.engine_setup_done && self.zt.has_token(),
                "running": self.engine_up,
                "helper": crate::service::installed(),
                "helperOld": crate::service::outdated(),
                "online": self.internet,
            },
            "busy": self.busy,
            "profile": {
                "name": p.name, "status": p.status, "startup": p.startup, "notify": p.notify, "theme": p.theme,
                "avatar": bunny_or_default(&p.avatar, &p.color).0, "color": bunny_or_default(&p.avatar, &p.color).1,
                "bg": bunny_bg_or_auto(&p.bg),
            },
            "myGame": if self.join_state == "ok" { games::detect().map(|g| g.name) } else { None },
            "rooms": rooms,
            "room": room,
        })
    }

    // ------------------------------------------------------------ quick commands (run under the lock)

    /// Saves whichever profile fields are given; settings apply one at a time as they change.
    pub fn save_profile(&mut self, a: &Value) -> Result<(), UserError> {
        if let Some(name) = a["name"].as_str() {
            let name = name.trim().to_string();
            if name.chars().count() < 2 || name.chars().count() > 20 {
                return err("Pick a name with 2 to 20 characters.");
            }
            self.s.profile.name = name;
        }
        if let Some(st @ ("online" | "away" | "invisible")) = a["status"].as_str() {
            self.s.profile.status = st.to_string();
        }
        if let Some(v) = a["startup"].as_bool() {
            self.s.profile.startup = v;
            sys::set_startup(v);
        }
        if let Some(v) = a["notify"].as_bool() {
            self.s.profile.notify = v;
        }
        if let (Some(s), Some(c)) = (a["avatar"].as_str(), a["color"].as_str()) {
            (self.s.profile.avatar, self.s.profile.color) = bunny_or_default(s, c);
        }
        if let Some(bg) = a["bg"].as_str() {
            self.s.profile.bg = bunny_bg_or_auto(bg);
        }
        self.s.save();
        Ok(())
    }

    pub fn set_theme(&mut self, theme: &str) {
        if matches!(theme, "system" | "light" | "dark") {
            self.s.profile.theme = theme.to_string();
            self.s.save();
        }
    }

    pub fn create_room(&mut self) -> Result<(), UserError> {
        self.tick();
        let Some(node) = self.node.clone() else { return err("The network engine isn't running. Try the check-up.") };
        let name = format!("{}\u{2019}s room", self.s.profile.name);
        let subnet = (SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(7) % 254 + 1) as u8;
        let id = self
            .zt
            .create_room_network(&node, &name, subnet)
            .map_err(|_| UserError("Couldn't start a room. Try the check-up.".into()))?;
        let _ = self.zt.authorize(&id, &node);
        self.s.rooms.push(RoomInfo { id: id.clone(), name, is_host: true, last_used: now_secs(), ..Default::default() });
        self.enter(&id)
    }

    pub fn join_room(&mut self, code: &str) -> Result<(), UserError> {
        let Some(id) = normalize_code(code) else {
            return err("Room codes look like D0AA-9ECA-277A-02F0. Check it and try again.");
        };
        if !self.s.rooms.iter().any(|r| r.id == id) {
            let hosted_here = self.node.as_deref().is_some_and(|n| id.starts_with(n)) && self.zt.controller_has(&id);
            self.s.rooms.push(RoomInfo { id: id.clone(), name: "Friend\u{2019}s room".into(), is_host: hosted_here, last_used: now_secs(), ..Default::default() });
        }
        self.enter(&id)
    }

    pub fn open_room(&mut self, id: &str) -> Result<(), UserError> {
        if !self.s.rooms.iter().any(|r| r.id == id) {
            return err("That room isn't in your list anymore.");
        }
        self.enter(id)
    }

    fn enter(&mut self, id: &str) -> Result<(), UserError> {
        if self.s.current_room.as_deref().is_some_and(|c| c != id) {
            self.leave();
        }
        if let Some(r) = self.s.rooms.iter_mut().find(|r| r.id == id) {
            r.last_used = now_secs();
        }
        self.s.current_room = Some(id.to_string());
        self.s.save();
        self.join_state = "joining";
        self.join_started = Instant::now();
        self.net_private = None;
        self.adapter_name = None;
        self.room_mac = None;
        self.net_check_at = Instant::now();
        self.zt.join(id).map_err(|_| UserError("The network engine didn't answer. Try the check-up.".into()))?;
        Ok(())
    }

    pub fn leave(&mut self) {
        if let Some(id) = self.s.current_room.take() {
            let _ = self.zt.leave(&id);
        }
        self.s.save();
        self.join_state = "none";
        self.my_ip = None;
    }

    /// Hosts rename the room for everyone (friends' Burrows pick it up from the engine).
    /// For a friend's room this sets your private nickname; an empty name clears it.
    pub fn rename_room(&mut self, id: &str, name: &str) -> Result<(), UserError> {
        let name: String = name.trim().chars().take(40).collect();
        let Some(room) = self.s.rooms.iter().find(|r| r.id == id).cloned() else {
            return err("That room isn't in your list anymore.");
        };
        if room.is_host {
            if name.chars().count() < 2 {
                return err("Pick a room name with at least 2 characters.");
            }
            self.zt
                .rename_room_network(id, &name)
                .map_err(|_| UserError("Couldn't rename the room. Is the network engine running?".into()))?;
            if let Some(r) = self.s.rooms.iter_mut().find(|r| r.id == id) {
                r.name = name;
            }
        } else if let Some(r) = self.s.rooms.iter_mut().find(|r| r.id == id) {
            r.nickname = name;
        }
        self.s.save();
        Ok(())
    }

    pub fn forget_room(&mut self, id: &str) {
        let Some(pos) = self.s.rooms.iter().position(|r| r.id == id) else { return };
        if self.s.current_room.as_deref() == Some(id) {
            self.leave();
        }
        let room = self.s.rooms.remove(pos);
        if room.is_host {
            let _ = self.zt.delete_room_network(id);
        }
        self.s.save();
    }
}

// ---------------------------------------------------------------- slow commands (lock released while waiting)

pub fn setup_engine(core: &Arc<Mutex<Core>>) -> Result<(), UserError> {
    let set_busy = |text: Option<&str>| {
        if let Ok(mut c) = core.lock() {
            c.busy = text.map(str::to_string);
        }
    };
    let result = (|| {
        let mut msi = None;
        if !sys::engine_installed() {
            set_busy(Some("Downloading the network engine…"));
            let dir = std::env::temp_dir().join("Burrow");
            let _ = std::fs::create_dir_all(&dir);
            let path = dir.join("ZeroTierOne.msi");
            if !sys::download("https://download.zerotier.com/dist/ZeroTier%20One.msi", &path) {
                return err("Couldn't download the network engine. Check your internet and try again.");
            }
            msi = Some(path);
        }

        set_busy(Some("Waiting for Windows to say it's okay…"));
        let token = sys::app_dir().join("authtoken.secret");
        let token = token.to_string_lossy().to_string();
        let msi_text = msi.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        let code = sys::run_elevated(&["setup", &token, &msi_text]);
        match code {
            None => return err("Windows needs your OK to set up the network. Try again and pick Yes."),
            Some(helper::OK) => {}
            Some(helper::BAD_SIGNATURE) => return err("The download didn't look right, so Burrow stopped for safety. Try again in a bit."),
            Some(helper::TOKEN_TIMEOUT) => return err("The network engine is taking a while to start. Give it a minute and try again."),
            Some(_) => return err("Setup didn't finish. Try again, or restart your PC if it keeps happening."),
        }

        set_busy(Some("Almost there…"));
        let mut c = core.lock().map_err(|_| UserError("Burrow got confused. Please restart it.".into()))?;
        if !c.zt.load_token() {
            return err("Setup finished but Burrow can't talk to the engine yet. Try again.");
        }
        c.s.engine_setup_done = true;
        c.s.setup_exe = sys::exe_path().to_string_lossy().to_string();
        c.s.save();
        c.presence.start();
        c.tick();
        Ok(())
    })();
    set_busy(None);
    result
}

/// Removes Burrow from this PC. Rooms are left (hosted ones closed) while the engine still runs,
/// the elevated helper removes the service, Program Files copy, firewall rules and optionally
/// ZeroTier, and a small cleanup script deletes the settings folder and this exe once Burrow exits.
pub fn uninstall(core: &Arc<Mutex<Core>>, remove_engine: bool, delete_exe: bool) -> Result<(), UserError> {
    {
        let mut c = core.lock().map_err(|_| UserError("Burrow got confused. Please restart it.".into()))?;
        c.busy = Some("Leaving your rooms\u{2026}".into());
        let rooms = c.s.rooms.clone();
        c.s.current_room = None;
        for r in &rooms {
            let _ = c.zt.leave(&r.id);
            if r.is_host {
                let _ = c.zt.delete_room_network(&r.id);
            }
        }
        sys::set_startup(false);
    }
    let set_busy = |t: Option<&str>| {
        if let Ok(mut c) = core.lock() {
            c.busy = t.map(str::to_string);
        }
    };
    set_busy(Some("Waiting for Windows to say it's okay\u{2026}"));
    let result = match sys::run_elevated(&["uninstall", if remove_engine { "engine" } else { "keep" }]) {
        None => err("Windows needs your OK to remove Burrow. Try again and pick Yes."),
        Some(_) => {
            schedule_cleanup(delete_exe);
            Ok(())
        }
    };
    set_busy(None);
    result
}

/// Burrow can't delete its own files while running, so it copies itself to Temp and starts that
/// copy with "--cleanup": the copy waits for this process to exit, then removes the settings
/// folder and (only if asked) the exe. See `run_cleanup`.
fn schedule_cleanup(delete_exe: bool) {
    let pid = std::process::id();
    let exe = sys::exe_path();
    let worker = std::env::temp_dir().join(format!("burrow-cleanup-{pid}.exe"));
    if std::fs::copy(&exe, &worker).is_err() {
        return;
    }
    let target = if delete_exe { exe.to_string_lossy().to_string() } else { "-".to_string() };
    let _ = std::process::Command::new(&worker)
        .arg("--cleanup")
        .arg(pid.to_string())
        .arg(sys::app_dir())
        .arg(target)
        .spawn();
}

/// "burrow.exe --cleanup <pid> <settings folder> <exe or ->": the uninstall's last step.
pub fn run_cleanup(args: &[String]) {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject};
    const SYNCHRONIZE: u32 = 0x0010_0000;

    let (Some(pid), Some(dir), Some(exe)) = (args.first(), args.get(1), args.get(2)) else { return };
    let dir = std::path::PathBuf::from(dir);
    // Only ever remove Burrow's own settings folder.
    if dir.file_name().and_then(|n| n.to_str()) != Some("Burrow") {
        return;
    }
    if let Ok(pid) = pid.parse::<u32>() {
        unsafe {
            let h = OpenProcess(SYNCHRONIZE, 0, pid);
            if !h.is_null() {
                WaitForSingleObject(h, 60_000);
                CloseHandle(h);
            }
        }
    }
    // Burrow's web view processes can hold the folder for a moment after the window closes.
    for _ in 0..40 {
        if !dir.exists() || std::fs::remove_dir_all(&dir).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    if exe != "-" {
        let exe = std::path::PathBuf::from(exe);
        for path in [exe.clone(), exe.with_extension("old"), exe.with_extension("new")] {
            for _ in 0..20 {
                if !path.exists() || std::fs::remove_file(&path).is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(300));
            }
        }
    }
    // Finally remove this temporary copy once it has exited.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let me = sys::exe_path();
    let _ = std::process::Command::new("cmd.exe")
        .raw_arg(format!("/c ping -n 3 127.0.0.1 >nul & del /f /q \"{}\"", me.display()))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

pub fn fix_network(core: &Arc<Mutex<Core>>) -> Result<(), UserError> {
    let target = core.lock().ok().and_then(|c| {
        let id = c.s.current_room.clone()?;
        let room = c.s.rooms.iter().find(|r| r.id == id)?;
        Some((c.room_mac.clone()?, sys::adapter_name_for(&room.name)))
    });
    let Some((mac, name)) = target else { return err("Join a room first, and wait until you're connected.") };
    // First time: also install the Burrow Helper, so later rooms fix themselves.
    let mode = if crate::service::installed() { "fixnet" } else { "installhelper" };
    match sys::run_elevated(&[mode, &mac, &name]) {
        None => return err("Windows needs your OK for this fix. Try again and pick Yes."),
        Some(helper::OK) | Some(helper::NOT_STICKING) | Some(_) => {}
    };
    // Trust what Windows reports now, not just the helper's exit code.
    // The helper may have just been installed: hand it the room list right away.
    if let Ok(c) = core.lock() {
        c.s.save();
    }
    let state = sys::room_adapter_state(&mac);
    let fixed = state.0 == Some(true)
        && state.1.as_ref().is_some_and(|n| n == &name || n.starts_with(&format!("{name} ")));
    if let Ok(mut c) = core.lock() {
        (c.net_private, c.adapter_name) = state;
        c.net_check_at = Instant::now() + Duration::from_secs(10);
    }
    if !fixed {
        return err("Windows didn't keep the change. Try once more. If it still won't stick, the details are in Burrow's fix.log.");
    }
    Ok(())
}

/// After Burrow updates itself, the helper in Program Files is still the old copy. This refreshes it
/// (and Burrow's firewall rules) with one Windows prompt.
pub fn refresh_helper(core: &Arc<Mutex<Core>>) -> Result<(), UserError> {
    match sys::run_elevated(&["refreshhelper"]) {
        None => return err("Windows needs your OK for this. Try again and pick Yes."),
        Some(helper::OK) => {}
        Some(_) => return err("The helper didn't update. Try again in a moment."),
    }
    // The refreshed helper starts from a clean folder: hand it the room list again.
    if let Ok(c) = core.lock() {
        c.s.save();
    }
    Ok(())
}
