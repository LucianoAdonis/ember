//! Passphrase vault: a key derived with Argon2id seals every private field
//! with XChaCha20-Poly1305. Without the passphrase the data can't be read,
//! and there is no recovery if it's forgotten.

use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine as _;
use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};

use crate::error::{Error, Result};

const PREFIX: &str = "enc1:";
const NONCE_LEN: usize = 24;
pub const SALT_LEN: usize = 16;
const CHECK_PLAINTEXT: &str = "ember-vault-ok";

#[derive(Clone)]
pub struct VaultKey([u8; 32]);

impl std::fmt::Debug for VaultKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("VaultKey(..)")
    }
}

impl Drop for VaultKey {
    fn drop(&mut self) {
        self.0 = [0; 32];
    }
}

pub fn new_salt() -> Vec<u8> {
    use chacha20poly1305::aead::rand_core::RngCore;
    let mut salt = vec![0u8; SALT_LEN];
    OsRng.fill_bytes(&mut salt);
    salt
}

/// Argon2id, 64 MiB, 3 passes: slow enough to resist guessing, about half a second on a laptop.
pub fn derive(passphrase: &str, salt: &[u8]) -> Result<VaultKey> {
    if passphrase.chars().count() < 4 {
        return Err(Error::Invalid(
            "Use a passphrase of at least 4 characters.".into(),
        ));
    }
    let params =
        Params::new(64 * 1024, 3, 1, Some(32)).map_err(|e| Error::Invalid(e.to_string()))?;
    let mut out = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(passphrase.as_bytes(), salt, &mut out)
        .map_err(|e| Error::Invalid(e.to_string()))?;
    Ok(VaultKey(out))
}

pub fn is_sealed(s: &str) -> bool {
    s.starts_with(PREFIX)
}

pub fn seal(key: &VaultKey, plain: &str) -> String {
    let cipher = XChaCha20Poly1305::new((&key.0).into());
    let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
    let ct = cipher
        .encrypt(&nonce, plain.as_bytes())
        .expect("encryption cannot fail");
    let mut buf = nonce.to_vec();
    buf.extend(ct);
    format!(
        "{PREFIX}{}",
        base64::engine::general_purpose::STANDARD_NO_PAD.encode(buf)
    )
}

pub fn open(key: &VaultKey, sealed: &str) -> Result<String> {
    let raw = sealed
        .strip_prefix(PREFIX)
        .ok_or_else(|| Error::Invalid("not sealed".into()))?;
    let buf = base64::engine::general_purpose::STANDARD_NO_PAD
        .decode(raw)
        .map_err(|_| Error::Invalid("damaged vault data".into()))?;
    if buf.len() < NONCE_LEN {
        return Err(Error::Invalid("damaged vault data".into()));
    }
    let (nonce, ct) = buf.split_at(NONCE_LEN);
    let cipher = XChaCha20Poly1305::new((&key.0).into());
    let plain = cipher
        .decrypt(XNonce::from_slice(nonce), ct)
        .map_err(|_| Error::Locked("Wrong passphrase.".into()))?;
    String::from_utf8(plain).map_err(|_| Error::Invalid("damaged vault data".into()))
}

/// A sealed known value stored next to the salt, to check a passphrase.
pub fn check_value(key: &VaultKey) -> String {
    seal(key, CHECK_PLAINTEXT)
}

pub fn verify(key: &VaultKey, check: &str) -> bool {
    matches!(open(key, check), Ok(v) if v == CHECK_PLAINTEXT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_wrong_pass() {
        let salt = new_salt();
        let k = derive("correct horse", &salt).unwrap();
        let s = seal(&k, "she remembers everything");
        assert!(is_sealed(&s));
        assert_eq!(open(&k, &s).unwrap(), "she remembers everything");
        let wrong = derive("wrong horse", &salt).unwrap();
        assert!(open(&wrong, &s).is_err());
        assert!(verify(&k, &check_value(&k)));
        assert!(!verify(&wrong, &check_value(&k)));
    }
}
