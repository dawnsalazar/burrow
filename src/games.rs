//! Spots well-known LAN-capable games by process name so Burrow can show a friendly tip.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::sys;

#[derive(Clone)]
pub struct Game {
    pub name: &'static str,
    pub tip: &'static str,
}

const GENERIC: &str = "Look for a LAN or Direct Connect option. If it asks for an IP, use the host's LAN address from Burrow.";
const STARDEW: &str = "Open Co-op, then Join LAN Game. Your friends' farms show up there.";
const TERRARIA: &str = "Choose Multiplayer, then Join via IP, and type the host's LAN address.";

/// (process name, lower case without .exe) -> game
const KNOWN: &[(&str, Game)] = &[
    ("stardew valley", Game { name: "Stardew Valley", tip: STARDEW }),
    ("stardewmoddingapi", Game { name: "Stardew Valley", tip: STARDEW }),
    ("terraria", Game { name: "Terraria", tip: TERRARIA }),
    ("tmodloader", Game { name: "Terraria", tip: TERRARIA }),
    ("minecraft.windows", Game { name: "Minecraft", tip: "Open the Friends tab. Worlds in this room appear under LAN Games." }),
    ("valheim", Game { name: "Valheim", tip: GENERIC }),
    ("factorio", Game { name: "Factorio", tip: GENERIC }),
    ("dontstarve_steam_x64", Game { name: "Don't Starve Together", tip: GENERIC }),
    ("aoe2de_s", Game { name: "Age of Empires II", tip: GENERIC }),
    ("projectzomboid64", Game { name: "Project Zomboid", tip: GENERIC }),
    ("starbound", Game { name: "Starbound", tip: GENERIC }),
    ("7daystodie", Game { name: "7 Days to Die", tip: GENERIC }),
    ("corekeeper", Game { name: "Core Keeper", tip: GENERIC }),
    ("raft", Game { name: "Raft", tip: GENERIC }),
    ("lethal company", Game { name: "Lethal Company", tip: GENERIC }),
    ("borderlands2", Game { name: "Borderlands 2", tip: GENERIC }),
    ("left4dead2", Game { name: "Left 4 Dead 2", tip: GENERIC }),
];

static CACHE: Mutex<Option<(Instant, Option<Game>)>> = Mutex::new(None);

/// Checks running processes at most every 5 seconds, so it stays cheap on slow PCs.
pub fn detect() -> Option<Game> {
    let mut cache = CACHE.lock().ok()?;
    if let Some((at, g)) = cache.as_ref() {
        if at.elapsed() < Duration::from_secs(5) {
            return g.clone();
        }
    }
    let names = sys::running_process_names();
    let found = KNOWN.iter().find(|(p, _)| names.iter().any(|n| n == p)).map(|(_, g)| g.clone());
    *cache = Some((Instant::now(), found.clone()));
    found
}
