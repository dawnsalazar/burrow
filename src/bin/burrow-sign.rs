//! Release signing for Burrow updates. Never shipped: only the person publishing releases runs it.
//!
//!   burrow-sign keygen <key file>                 make a new signing key (keep it private, back it up)
//!   burrow-sign pubkey <key file>                 print the public key to paste into src/updater.rs
//!   burrow-sign sign <key file> <version> <exe>   write <exe>.sig for a release
//!
//! The key file holds 64 hex characters (the 32-byte Ed25519 secret). The signature covers the
//! version as well as the exe, so an old signed exe can't be passed off as a newer release.

use ed25519_dalek::{Signer, SigningKey};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    (s.len() % 2 == 0).then_some(())?;
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

fn load(path: &str) -> SigningKey {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| fail(&format!("can't read {path}: {e}")));
    let bytes: [u8; 32] = unhex(&text).and_then(|b| b.try_into().ok()).unwrap_or_else(|| fail("key file must be 64 hex characters"));
    SigningKey::from_bytes(&bytes)
}

fn fail(msg: &str) -> ! {
    eprintln!("burrow-sign: {msg}");
    std::process::exit(1)
}

/// 32 random bytes from Windows' system RNG.
fn random32() -> [u8; 32] {
    #[link(name = "advapi32")]
    extern "system" {
        #[link_name = "SystemFunction036"]
        fn rtl_gen_random(buf: *mut u8, len: u32) -> u8;
    }
    let mut b = [0u8; 32];
    if unsafe { rtl_gen_random(b.as_mut_ptr(), 32) } == 0 {
        fail("couldn't get random bytes");
    }
    b
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["keygen", path] => {
            if std::path::Path::new(path).exists() {
                fail("that key file already exists; refusing to overwrite it");
            }
            if let Some(dir) = std::path::Path::new(path).parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let key = SigningKey::from_bytes(&random32());
            std::fs::write(path, hex(&key.to_bytes())).unwrap_or_else(|e| fail(&format!("can't write key: {e}")));
            println!("{}", hex(key.verifying_key().as_bytes()));
        }
        ["pubkey", path] => println!("{}", hex(load(path).verifying_key().as_bytes())),
        ["sign", path, version, exe] => {
            let key = load(path);
            let version = version.trim_start_matches(['v', 'V']);
            let data = std::fs::read(exe).unwrap_or_else(|e| fail(&format!("can't read {exe}: {e}")));
            let mut msg = format!("burrow-release-v1\n{version}\n").into_bytes();
            msg.extend_from_slice(&data);
            let sig = key.sign(&msg);
            let out = format!("{exe}.sig");
            std::fs::write(&out, hex(&sig.to_bytes())).unwrap_or_else(|e| fail(&format!("can't write {out}: {e}")));
            println!("signed {exe} as version {version} -> {out}");
        }
        _ => fail("usage: burrow-sign keygen|pubkey <key> | sign <key> <version> <exe>"),
    }
}
