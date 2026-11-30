// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Secrets: random tokens from the operating system, SHA-256 digests, constant-time
//! comparison, HMAC-SHA256, the admin tickets, and files written with mode 0600.

use std::io::Write;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::FleetError;

/// Random bytes in a token (256 bits).
pub const TOKEN_BYTES: usize = 32;
/// How long an admin ticket is valid, in seconds.
pub const TICKET_SECONDS: u64 = 60;

/// `n` random bytes from the operating system.
pub fn random_bytes(n: usize) -> Result<Vec<u8>, FleetError> {
    let mut bytes = vec![0; n];
    getrandom::fill(&mut bytes).map_err(|e| FleetError::Random(e.to_string()))?;
    Ok(bytes)
}

/// A new 256-bit token as 64 hex digits.
pub fn new_token() -> Result<String, FleetError> {
    Ok(hex(&random_bytes(TOKEN_BYTES)?))
}

/// Lower-case hex.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-256.
pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// The SHA-256 digest of a secret's text, in hex (what the registry keeps).
pub fn digest_hex(text: &str) -> String {
    hex(&sha256(text.as_bytes()))
}

/// Equal, without the time taken depending on where they differ. Lengths are compared
/// first; callers compare digests, which all have one length.
pub fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (x, y) in a.iter().zip(b) {
        diff |= x ^ y;
    }
    std::hint::black_box(diff) == 0
}

/// Whether `given` is the secret `expected`, comparing their digests in constant time.
pub fn matches(given: &str, expected: &str) -> bool {
    same(&sha256(given.as_bytes()), &sha256(expected.as_bytes()))
}

/// HMAC-SHA256 (RFC 2104).
pub fn hmac(key: &[u8], message: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut block = [0_u8; BLOCK];
    if key.len() > BLOCK {
        block[..32].copy_from_slice(&sha256(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(block.map(|b| b ^ 0x36));
    inner.update(message);
    let inner: [u8; 32] = inner.finalize().into();
    let mut outer = Sha256::new();
    outer.update(block.map(|b| b ^ 0x5c));
    outer.update(inner);
    outer.finalize().into()
}

/// What a ticket's MAC covers.
fn ticket_message(instance: &str, expiry: u64, nonce: &str) -> String {
    format!("rom-fleet ticket|{instance}|{expiry}|{nonce}")
}

/// A one-time admin ticket for `instance`, valid until `now + 60 s`: `<expiry>.<nonce>.<mac>`,
/// the MAC an HMAC over instance, expiry and nonce keyed with the manager's key.
pub fn new_ticket(key: &str, instance: &str, now: u64) -> Result<String, FleetError> {
    let expiry = now + TICKET_SECONDS;
    let nonce = hex(&random_bytes(16)?);
    let mac = hmac(
        key.as_bytes(),
        ticket_message(instance, expiry, &nonce).as_bytes(),
    );
    Ok(format!("{expiry}.{nonce}.{}", hex(&mac)))
}

/// A ticket read and checked: its nonce and expiry, when the MAC is right and it has not
/// expired (and does not claim to last longer than a ticket may).
pub fn check_ticket(key: &str, instance: &str, ticket: &str, now: u64) -> Option<(String, u64)> {
    let mut parts = ticket.split('.');
    let (expiry, nonce, mac) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || nonce.len() != 32 || mac.len() != 64 {
        return None;
    }
    if !nonce
        .bytes()
        .chain(mac.bytes())
        .all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    let expiry: u64 = expiry.parse().ok()?;
    let right = hmac(
        key.as_bytes(),
        ticket_message(instance, expiry, nonce).as_bytes(),
    );
    if !same(hex(&right).as_bytes(), mac.to_ascii_lowercase().as_bytes()) {
        return None;
    }
    (expiry >= now && expiry <= now + TICKET_SECONDS).then(|| (nonce.to_owned(), expiry))
}

/// Writes a secret file of mode 0600 (replacing any old one through a new file, so a reader
/// never sees half a secret).
pub fn write_secret(path: &Path, text: &str) -> Result<(), FleetError> {
    let parent = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(
        ".{}.new",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("secret")
    ));
    let _ = std::fs::remove_file(&tmp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
    file.write_all(text.as_bytes())?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// A secret file's text without its line end; `None` when it cannot be read or is empty.
pub fn read_secret(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let text = text.trim_end_matches(['\r', '\n']).to_owned();
    (!text.is_empty() && text.len() <= 1024).then_some(text)
}

/// Whether others than the owner may read a file.
pub fn readable_by_others(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o077 != 0)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_rfc_4231_case_2() {
        let mac = hmac(b"Jefe", b"what do ya want for nothing?");
        assert_eq!(
            hex(&mac),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn a_ticket_is_checked_once_for_its_instance_and_time() {
        let key = "k".repeat(64);
        let ticket = new_ticket(&key, "alpha", 1000).unwrap();
        assert!(check_ticket(&key, "alpha", &ticket, 1000).is_some());
        assert!(check_ticket(&key, "alpha", &ticket, 1060).is_some());
        assert!(
            check_ticket(&key, "alpha", &ticket, 1061).is_none(),
            "expired"
        );
        assert!(
            check_ticket(&key, "beta", &ticket, 1000).is_none(),
            "other instance"
        );
        assert!(check_ticket("other key", "alpha", &ticket, 1000).is_none());
        let forged = format!("2000{}", &ticket[4..]);
        assert!(check_ticket(&key, "alpha", &forged, 1000).is_none());
        // A ticket claiming to last longer than a minute is refused even with a right MAC.
        assert!(check_ticket(&key, "alpha", &ticket, 900).is_none());
    }

    #[test]
    fn secrets_compare_and_files_are_private() {
        assert!(matches("abc", "abc"));
        assert!(!matches("abc", "abd"));
        assert!(!same(b"a", b"ab"));
        let token = new_token().unwrap();
        assert_eq!(token.len(), 64);
        let dir = crate::test_dir("secret");
        let file = dir.join("admin.secret");
        write_secret(&file, &token).unwrap();
        assert_eq!(read_secret(&file).as_deref(), Some(token.as_str()));
        assert!(!readable_by_others(&file));
        write_secret(&file, "second").unwrap();
        assert_eq!(read_secret(&file).as_deref(), Some("second"));
    }
}
