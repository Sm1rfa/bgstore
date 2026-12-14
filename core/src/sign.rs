//! Ed25519 signatures and SHA-256 hashes.
//!
//! A `.sig` file holds the 64-byte Ed25519 signature of the exact bytes of the signed file,
//! written as 128 hex digits. Public and secret keys are 32 bytes, written as 64 hex digits.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use sha2::{Digest, Sha256};

pub fn to_hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn from_hex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

pub fn sha256_hex(data: &[u8]) -> String {
    to_hex(&Sha256::digest(data))
}

/// Check `sig_text` (hex) over `data` against any of the trusted public keys (hex).
pub fn verify(data: &[u8], sig_text: &str, trusted: &[&str]) -> Result<(), String> {
    let sig = from_hex(sig_text).ok_or("signature is not hex")?;
    let sig: [u8; 64] = sig.try_into().map_err(|_| "signature has the wrong length")?;
    let sig = Signature::from_bytes(&sig);
    for k in trusted {
        let Some(Ok(bytes)) = from_hex(k).map(<[u8; 32]>::try_from) else { continue };
        let Ok(key) = VerifyingKey::from_bytes(&bytes) else { continue };
        if key.verify_strict(data, &sig).is_ok() {
            return Ok(());
        }
    }
    Err("signature does not match the store's key".into())
}

/// Sign `data` with a secret key (hex); returns the signature as hex.
pub fn sign(data: &[u8], secret_hex: &str) -> Result<String, String> {
    let key = secret_key(secret_hex)?;
    Ok(to_hex(&key.sign(data).to_bytes()))
}

/// The public key (hex) that belongs to a secret key (hex).
pub fn public_key(secret_hex: &str) -> Result<String, String> {
    Ok(to_hex(secret_key(secret_hex)?.verifying_key().as_bytes()))
}

fn secret_key(secret_hex: &str) -> Result<SigningKey, String> {
    let b = from_hex(secret_hex).ok_or("secret key is not hex")?;
    let b: [u8; 32] = b.try_into().map_err(|_| "secret key must be 32 bytes")?;
    Ok(SigningKey::from_bytes(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_and_verify() {
        let secret = to_hex(&[7u8; 32]);
        let public = public_key(&secret).unwrap();
        let sig = sign(b"hello", &secret).unwrap();
        assert!(verify(b"hello", &sig, &[&public]).is_ok());
        assert!(verify(b"hello!", &sig, &[&public]).is_err());
        let other = public_key(&to_hex(&[8u8; 32])).unwrap();
        assert!(verify(b"hello", &sig, &[&other]).is_err());
        assert!(verify(b"hello", &sig, &[&other, &public]).is_ok());
    }

    #[test]
    fn hex_roundtrip() {
        assert_eq!(from_hex(&to_hex(&[0, 1, 255])).unwrap(), vec![0, 1, 255]);
        assert!(from_hex("abc").is_none());
    }
}
