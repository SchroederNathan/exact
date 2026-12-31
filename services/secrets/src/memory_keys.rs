//! Real P-256 ECDSA + ECDH + ECIES in-memory key store for hostless `exact test`
//! (feature-gated behind `memory-keys` so production phone apps never link it; P9).
//!
//! Public keys use X9.63 uncompressed format (`0x04 || X || Y`, 65 bytes), matching Apple's
//! `SecKeyCopyExternalRepresentation` and Android's `ECPublicKey`.
//! Signatures use ASN.1 DER (`ECDSA-SHA256`), matching both Secure Enclave and Android Keystore.
//! ECIES decrypt matches Apple's `kSecKeyAlgorithmECIESEncryptionCofactorVariableIVX963SHA256AESGCM`
//! (`ephemeral_pubkey(65) || ciphertext || gcm_tag(16)` with X9.63-SHA256 KDF -> 16-byte AES-128 key + 16-byte IV/12-byte GCM nonce).

use crate::native::{HardwareKeyStore, KeyInfo, KeyOptions, SecretError, UnlockPolicy};
use p256::ecdh::diffie_hellman;
use p256::ecdsa::{signature::Signer, DerSignature, SigningKey};
use p256::elliptic_curve::sec1::ToSec1Point;
use p256::{PublicKey, SecretKey};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_128_GCM};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::Mutex;

struct StoredKey {
    secret: SecretKey,
    unlock: UnlockPolicy,
    access_group: Option<String>,
}

/// Per-test in-memory P-256 hardware-key store (P12: zero process-wide state).
#[derive(Default)]
pub struct MemoryHardwareKeys {
    keys: Mutex<BTreeMap<String, StoredKey>>,
    /// Test fault hook: when set, operations requiring unlock fail with `E_PRESENCE` or `E_CANCELLED`.
    unlock_fault: Mutex<Option<(&'static str, String)>>,
}

impl MemoryHardwareKeys {
    pub fn new() -> Self {
        Self::default()
    }

    /// Simulates a failed or cancelled biometric/passcode prompt on the next protected key op.
    pub fn set_unlock_fault(&self, fault: Option<(&'static str, String)>) {
        *self.unlock_fault.lock().unwrap_or_else(|e| e.into_inner()) = fault;
    }

    fn check_unlock(&self, policy: UnlockPolicy, options: &KeyOptions) -> Result<(), SecretError> {
        if policy == UnlockPolicy::None {
            return Ok(());
        }
        if let Some((code, msg)) = self
            .unlock_fault
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            return Err(SecretError::new(code, msg));
        }
        if options
            .prompt
            .as_deref()
            .is_some_and(|p| p.trim().is_empty())
        {
            return Err(SecretError::new(
                "E_INVALID",
                "unlock prompt words must not be empty",
            ));
        }
        Ok(())
    }

    fn generate_secret() -> Result<SecretKey, SecretError> {
        let mut raw = [0u8; 32];
        for _ in 0..16 {
            getrandom::fill(&mut raw)
                .map_err(|e| SecretError::new("E_CRYPTO", format!("rng failed: {e}")))?;
            if let Ok(sk) = SecretKey::from_slice(&raw) {
                return Ok(sk);
            }
        }
        Err(SecretError::new("E_CRYPTO", "failed to generate P-256 key"))
    }

    fn public_bytes(secret: &SecretKey) -> Vec<u8> {
        secret.public_key().to_sec1_point(false).as_bytes().to_vec()
    }
}

/// X9.63 KDF with SHA-256 (matching Apple's `kSecKeyAlgorithmECIESEncryptionCofactorVariableIVX963SHA256AESGCM`).
fn x963_kdf_sha256(shared_secret: &[u8], shared_info: &[u8], out: &mut [u8]) {
    let mut counter: u32 = 1;
    let mut written = 0;
    while written < out.len() {
        let mut hasher = Sha256::new();
        hasher.update(shared_secret);
        hasher.update(counter.to_be_bytes());
        hasher.update(shared_info);
        let digest = hasher.finalize();
        let take = (out.len() - written).min(digest.len());
        out[written..written + take].copy_from_slice(&digest[..take]);
        written += take;
        counter += 1;
    }
}

/// Encrypts `plaintext` to a 65-byte X9.63 uncompressed P-256 `recipient_public_key` using
/// `ECIES-X9.63-SHA256-AES128-GCM` (wire-compatible with Apple Secure Enclave ECIES decrypt).
pub fn ecies_encrypt(
    recipient_public_key: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, SecretError> {
    let recipient_pk = PublicKey::from_sec1_bytes(recipient_public_key)
        .map_err(|_| SecretError::new("E_INVALID", "invalid P-256 public key"))?;
    let eph = MemoryHardwareKeys::generate_secret()?;
    let eph_pub = MemoryHardwareKeys::public_bytes(&eph);
    let shared = diffie_hellman(eph.to_nonzero_scalar(), recipient_pk.as_affine());
    let mut key_and_iv = [0u8; 32];
    x963_kdf_sha256(
        shared.raw_secret_bytes().as_slice(),
        &eph_pub,
        &mut key_and_iv,
    );
    let key = LessSafeKey::new(
        UnboundKey::new(&AES_128_GCM, &key_and_iv[..16])
            .map_err(|_| SecretError::new("E_CRYPTO", "AES key error"))?,
    );
    let nonce = Nonce::try_assume_unique_for_key(&key_and_iv[16..28])
        .map_err(|_| SecretError::new("E_CRYPTO", "AES nonce error"))?;
    let mut in_out = plaintext.to_vec();
    key.seal_in_place_append_tag(nonce, Aad::empty(), &mut in_out)
        .map_err(|_| SecretError::new("E_CRYPTO", "ECIES encryption failed"))?;
    let mut out = Vec::with_capacity(eph_pub.len() + in_out.len());
    out.extend_from_slice(&eph_pub);
    out.extend_from_slice(&in_out);
    Ok(out)
}

impl HardwareKeyStore for MemoryHardwareKeys {
    fn make(&self, name: &str, options: &KeyOptions) -> Result<KeyInfo, SecretError> {
        let secret = Self::generate_secret()?;
        let public_key = Self::public_bytes(&secret);
        let mut map = self.keys.lock().unwrap_or_else(|e| e.into_inner());
        map.insert(
            name.to_owned(),
            StoredKey {
                secret,
                unlock: options.unlock,
                access_group: options.access_group.clone(),
            },
        );
        Ok(KeyInfo {
            public_key,
            hardware_backed: true,
            strong_box: true,
        })
    }

    fn public_key(&self, name: &str, options: &KeyOptions) -> Result<Option<KeyInfo>, SecretError> {
        let map = self.keys.lock().unwrap_or_else(|e| e.into_inner());
        let Some(entry) = map.get(name) else {
            return Ok(None);
        };
        if entry.access_group != options.access_group {
            return Ok(None);
        }
        Ok(Some(KeyInfo {
            public_key: Self::public_bytes(&entry.secret),
            hardware_backed: true,
            strong_box: true,
        }))
    }

    fn sign(&self, name: &str, data: &[u8], options: &KeyOptions) -> Result<Vec<u8>, SecretError> {
        let (secret, unlock) = {
            let map = self.keys.lock().unwrap_or_else(|e| e.into_inner());
            let entry = map
                .get(name)
                .filter(|e| e.access_group == options.access_group)
                .ok_or_else(|| {
                    SecretError::new("E_NOT_FOUND", format!("key `{name}` not found"))
                })?;
            (entry.secret.clone(), entry.unlock)
        };
        self.check_unlock(unlock, options)?;
        let signing = SigningKey::from(&secret);
        let sig: DerSignature = signing.sign(data);
        Ok(sig.as_bytes().to_vec())
    }

    fn decrypt(
        &self,
        name: &str,
        ciphertext: &[u8],
        options: &KeyOptions,
    ) -> Result<Vec<u8>, SecretError> {
        if ciphertext.len() < 65 + 16 {
            return Err(SecretError::new(
                "E_INVALID",
                "ECIES ciphertext too short (need 65-byte ephemeral public key + 16-byte tag)",
            ));
        }
        let (secret, unlock) = {
            let map = self.keys.lock().unwrap_or_else(|e| e.into_inner());
            let entry = map
                .get(name)
                .filter(|e| e.access_group == options.access_group)
                .ok_or_else(|| {
                    SecretError::new("E_NOT_FOUND", format!("key `{name}` not found"))
                })?;
            (entry.secret.clone(), entry.unlock)
        };
        self.check_unlock(unlock, options)?;
        let (eph_bytes, ct_and_tag) = ciphertext.split_at(65);
        let eph_pk = PublicKey::from_sec1_bytes(eph_bytes)
            .map_err(|_| SecretError::new("E_INVALID", "invalid ephemeral P-256 public key"))?;
        let shared = diffie_hellman(secret.to_nonzero_scalar(), eph_pk.as_affine());
        let mut key_and_iv = [0u8; 32];
        x963_kdf_sha256(
            shared.raw_secret_bytes().as_slice(),
            eph_bytes,
            &mut key_and_iv,
        );
        let key = LessSafeKey::new(
            UnboundKey::new(&AES_128_GCM, &key_and_iv[..16])
                .map_err(|_| SecretError::new("E_CRYPTO", "AES key error"))?,
        );
        let nonce = Nonce::try_assume_unique_for_key(&key_and_iv[16..28])
            .map_err(|_| SecretError::new("E_CRYPTO", "AES nonce error"))?;
        let mut buf = ct_and_tag.to_vec();
        let plain = key
            .open_in_place(nonce, Aad::empty(), &mut buf)
            .map_err(|_| SecretError::new("E_CRYPTO", "ECIES decryption failed"))?;
        Ok(plain.to_vec())
    }

    fn agree(
        &self,
        name: &str,
        peer_public_key: &[u8],
        options: &KeyOptions,
    ) -> Result<Vec<u8>, SecretError> {
        let (secret, unlock) = {
            let map = self.keys.lock().unwrap_or_else(|e| e.into_inner());
            let entry = map
                .get(name)
                .filter(|e| e.access_group == options.access_group)
                .ok_or_else(|| {
                    SecretError::new("E_NOT_FOUND", format!("key `{name}` not found"))
                })?;
            (entry.secret.clone(), entry.unlock)
        };
        self.check_unlock(unlock, options)?;
        let peer_pk = PublicKey::from_sec1_bytes(peer_public_key)
            .map_err(|_| SecretError::new("E_INVALID", "invalid peer P-256 public key"))?;
        let shared = diffie_hellman(secret.to_nonzero_scalar(), peer_pk.as_affine());
        Ok(shared.raw_secret_bytes().to_vec())
    }

    fn delete(&self, name: &str, options: &KeyOptions) -> Result<(), SecretError> {
        let mut map = self.keys.lock().unwrap_or_else(|e| e.into_inner());
        if map
            .get(name)
            .is_some_and(|e| e.access_group == options.access_group)
        {
            map.remove(name);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::{signature::Verifier, VerifyingKey};

    #[test]
    fn memory_p256_keys_sign_agree_decrypt_and_delete() {
        let store = MemoryHardwareKeys::new();
        let opts = KeyOptions::default();
        let alice = store.make("alice", &opts).unwrap();
        let bob = store.make("bob", &opts).unwrap();
        assert_eq!(alice.public_key.len(), 65);
        assert_eq!(alice.public_key[0], 0x04);
        assert_eq!(
            store.public_key("alice", &opts).unwrap(),
            Some(alice.clone())
        );

        // ECDSA-SHA256 sign + verify
        let msg = b"hello hardware key";
        let sig_bytes = store.sign("alice", msg, &opts).unwrap();
        let vk = VerifyingKey::from_sec1_bytes(&alice.public_key).unwrap();
        let der = DerSignature::from_bytes(&sig_bytes).unwrap();
        vk.verify(msg, &der).unwrap();

        // ECDH agreement symmetry
        let s1 = store.agree("alice", &bob.public_key, &opts).unwrap();
        let s2 = store.agree("bob", &alice.public_key, &opts).unwrap();
        assert_eq!(s1.len(), 32);
        assert_eq!(s1, s2);

        // ECIES encrypt -> decrypt
        let ct = ecies_encrypt(&alice.public_key, b"secret message").unwrap();
        let pt = store.decrypt("alice", &ct, &opts).unwrap();
        assert_eq!(pt, b"secret message");

        // Delete removes key
        store.delete("alice", &opts).unwrap();
        assert_eq!(store.public_key("alice", &opts).unwrap(), None);
        assert_eq!(
            store.sign("alice", msg, &opts).unwrap_err().code,
            "E_NOT_FOUND"
        );
    }
}
