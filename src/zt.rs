//! Talks to the local ZeroTier One service (the "engine") over its localhost JSON API.

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

use crate::sys;

pub struct ZeroTier {
    token: Option<String>,
    port: u16,
}

#[derive(Debug)]
pub enum ZtError {
    NoToken,
    Io,
    Status(u16),
    Parse,
}

pub type ZtResult<T> = Result<T, ZtError>;

pub fn program_data() -> PathBuf {
    let base = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    PathBuf::from(base).join("ZeroTier").join("One")
}

fn token_candidates() -> Vec<PathBuf> {
    let local = sys::local_app_data();
    vec![
        sys::app_dir().join("authtoken.secret"),
        local.join("ZeroTier").join("authtoken.secret"), // made by ZeroTier's own tray UI
        program_data().join("authtoken.secret"),        // readable only when elevated
    ]
}

impl ZeroTier {
    pub fn new() -> Self {
        let mut z = ZeroTier { token: None, port: 9993 };
        z.load_token();
        z
    }

    pub fn has_token(&self) -> bool {
        self.token.is_some()
    }

    /// Finds an API token Burrow can read. False means the one-time elevated setup is needed.
    pub fn load_token(&mut self) -> bool {
        for p in token_candidates() {
            if let Ok(t) = std::fs::read_to_string(&p) {
                let t = t.trim().to_string();
                if !t.is_empty() {
                    self.token = Some(t);
                    if let Ok(port) = std::fs::read_to_string(program_data().join("zerotier-one.port")) {
                        if let Ok(port) = port.trim().parse() {
                            self.port = port;
                        }
                    }
                    return true;
                }
            }
        }
        self.token = None;
        false
    }

    /// Minimal HTTP/1.1 client: the API only listens on 127.0.0.1, so no TLS or crates needed.
    fn request(&self, method: &str, path: &str, body: Option<&Value>) -> ZtResult<Value> {
        let token = self.token.as_deref().ok_or(ZtError::NoToken)?;
        let addr = SocketAddr::from(([127, 0, 0, 1], self.port));
        let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).map_err(|_| ZtError::Io)?;
        s.set_read_timeout(Some(Duration::from_secs(5))).ok();
        s.set_write_timeout(Some(Duration::from_secs(5))).ok();

        let body_text = match (body, method) {
            (Some(b), _) => b.to_string(),
            (None, "POST") => "{}".to_string(),
            _ => String::new(),
        };
        let req = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nX-ZT1-Auth: {token}\r\nConnection: close\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body_text}",
            body_text.len()
        );
        s.write_all(req.as_bytes()).map_err(|_| ZtError::Io)?;

        let mut raw = Vec::new();
        s.read_to_end(&mut raw).map_err(|_| ZtError::Io)?;
        let split = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or(ZtError::Parse)?;
        let head = String::from_utf8_lossy(&raw[..split]);
        let code: u16 = head
            .split_whitespace()
            .nth(1)
            .and_then(|c| c.parse().ok())
            .ok_or(ZtError::Parse)?;
        let mut payload = raw[split + 4..].to_vec();
        if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
            payload = dechunk(&payload);
        }
        if !(200..300).contains(&code) {
            return Err(ZtError::Status(code));
        }
        if payload.iter().all(|b| b.is_ascii_whitespace()) {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&payload).map_err(|_| ZtError::Parse)
    }

    pub fn status(&self) -> ZtResult<Value> {
        self.request("GET", "/status", None)
    }
    pub fn networks(&self) -> ZtResult<Value> {
        self.request("GET", "/network", None)
    }
    pub fn network(&self, id: &str) -> ZtResult<Value> {
        self.request("GET", &format!("/network/{id}"), None)
    }
    pub fn join(&self, id: &str) -> ZtResult<Value> {
        self.request("POST", &format!("/network/{id}"), None)
    }
    pub fn leave(&self, id: &str) -> ZtResult<Value> {
        self.request("DELETE", &format!("/network/{id}"), None)
    }
    pub fn peers(&self) -> ZtResult<Value> {
        self.request("GET", "/peer", None)
    }

    // ---- Built-in controller: this PC hosts the room's network itself, no account needed ----

    pub fn create_room_network(&self, node: &str, name: &str, subnet: u8) -> ZtResult<String> {
        let cfg = json!({
            "name": name,
            "private": true,
            "enableBroadcast": true,
            "multicastLimit": 64,
            "v4AssignMode": { "zt": true },
            "ipAssignmentPools": [{ "ipRangeStart": format!("10.147.{subnet}.1"), "ipRangeEnd": format!("10.147.{subnet}.254") }],
            "routes": [{ "target": format!("10.147.{subnet}.0/24"), "via": null }],
        });
        let net = self.request("POST", &format!("/controller/network/{node}______"), Some(&cfg))?;
        net["id"].as_str().map(str::to_string).ok_or(ZtError::Parse)
    }

    pub fn controller_members(&self, id: &str) -> ZtResult<Vec<String>> {
        let v = self.request("GET", &format!("/controller/network/{id}/member"), None)?;
        Ok(v.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default())
    }

    pub fn member_authorized(&self, id: &str, member: &str) -> ZtResult<bool> {
        let v = self.request("GET", &format!("/controller/network/{id}/member/{member}"), None)?;
        Ok(v["authorized"].as_bool() == Some(true))
    }

    pub fn authorize(&self, id: &str, member: &str) -> ZtResult<()> {
        self.set_authorized(id, member, true)
    }

    /// Lets a member into (or out of) a room this PC hosts.
    pub fn set_authorized(&self, id: &str, member: &str, on: bool) -> ZtResult<()> {
        self.request("POST", &format!("/controller/network/{id}/member/{member}"), Some(&json!({ "authorized": on })))?;
        Ok(())
    }

    pub fn controller_has(&self, id: &str) -> bool {
        self.request("GET", &format!("/controller/network/{id}"), None).is_ok()
    }

    pub fn rename_room_network(&self, id: &str, name: &str) -> ZtResult<()> {
        self.request("POST", &format!("/controller/network/{id}"), Some(&json!({ "name": name })))?;
        Ok(())
    }

    pub fn delete_room_network(&self, id: &str) -> ZtResult<()> {
        self.request("DELETE", &format!("/controller/network/{id}"), None)?;
        Ok(())
    }
}

fn dechunk(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < data.len() {
        let Some(nl) = data[i..].windows(2).position(|w| w == b"\r\n") else { break };
        let size_text = String::from_utf8_lossy(&data[i..i + nl]);
        let Ok(size) = usize::from_str_radix(size_text.trim().split(';').next().unwrap_or("0"), 16) else { break };
        i += nl + 2;
        if size == 0 || i + size > data.len() {
            break;
        }
        out.extend_from_slice(&data[i..i + size]);
        i += size + 2;
    }
    out
}
