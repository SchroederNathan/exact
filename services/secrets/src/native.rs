//! Native compiled-code secrets store options and secure hardware key interfaces
//! (LLP 1279 step 5). Unlike `app.ts`, native code has no Exact-imposed 64 KiB cap and may
//! choose accessibility, biometric/passcode unlock with custom prompt words, cross-app access
//! groups, and non-exportable hardware-backed asymmetric keys.

use crate::SecretStore;
use exact_grants::{GrantSet, Operation, PRESENCE_PREFIX};
use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

/// When a kept secret can be read by the app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Accessible {
    /// Readable after first unlock after boot, never migrates to another device (default).
    #[default]
    AfterFirstUnlockThisDeviceOnly = 0,
    /// Readable after first unlock; may sync/migrate where the platform store supports it.
    AfterFirstUnlock = 1,
    /// Readable only while the device is unlocked, this device only.
    WhenUnlockedThisDeviceOnly = 2,
    /// Readable only while unlocked; may sync/migrate where the platform store supports it.
    WhenUnlocked = 3,
    /// Readable only while unlocked and a device passcode is set, this device only.
    WhenPasscodeSetThisDeviceOnly = 4,
}

impl Accessible {
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::AfterFirstUnlockThisDeviceOnly),
            1 => Some(Self::AfterFirstUnlock),
            2 => Some(Self::WhenUnlockedThisDeviceOnly),
            3 => Some(Self::WhenUnlocked),
            4 => Some(Self::WhenPasscodeSetThisDeviceOnly),
            _ => None,
        }
    }
}

/// Interactive person-verification policy protecting a secret or hardware key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum UnlockPolicy {
    #[default]
    None = 0,
    /// Biometry (face/finger) or device passcode/PIN/pattern.
    UserPresence = 1,
    /// Biometry only; survives enrollment changes.
    BiometryAny = 2,
    /// Biometry only; invalidated when enrollment changes.
    BiometryCurrentSet = 3,
    /// Device passcode/PIN/pattern only.
    DevicePasscode = 4,
}

impl UnlockPolicy {
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::None),
            1 => Some(Self::UserPresence),
            2 => Some(Self::BiometryAny),
            3 => Some(Self::BiometryCurrentSet),
            4 => Some(Self::DevicePasscode),
            _ => None,
        }
    }
}

/// Per-operation choices for reading, writing, or deleting a secret in the system store.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SecretOptions {
    pub accessible: Accessible,
    pub unlock: UnlockPolicy,
    /// Words shown in the system unlock prompt (Face ID / Touch ID / BiometricPrompt).
    pub prompt: Option<String>,
    /// Shared Keychain access group for sharing items across the author's apps (Apple).
    pub access_group: Option<String>,
    /// Carrier `(opening, request)` scope used to cancel an active interactive unlock prompt when
    /// a call drops, the opening closes, or the session ends.
    pub scope: (u64, u64),
}

/// Algorithm for a key that never leaves secure hardware.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum KeyAlgorithm {
    /// NIST P-256 (`secp256r1`): ECDSA-SHA256 signing, ECDH agreement, ECIES decrypt.
    #[default]
    P256 = 0,
}

impl KeyAlgorithm {
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::P256),
            _ => None,
        }
    }
}

/// Choices for creating or using a key that never leaves secure hardware.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyOptions {
    pub algorithm: KeyAlgorithm,
    pub unlock: UnlockPolicy,
    /// Words shown when the key requires biometric or passcode unlock.
    pub prompt: Option<String>,
    /// Shared Keychain access group on Apple platforms.
    pub access_group: Option<String>,
    /// Fail if discrete secure hardware (Secure Enclave / StrongBox / TPM) is absent instead of
    /// falling back to a TEE-backed keystore.
    pub require_hardware: bool,
    /// Carrier `(opening, request)` scope used to cancel an active interactive unlock prompt.
    pub scope: (u64, u64),
}

/// Metadata returned when creating or inspecting a hardware-backed key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyInfo {
    /// X9.63 uncompressed P-256 public key (`0x04 || X || Y`, 65 bytes).
    pub public_key: Vec<u8>,
    /// `true` when the private key is held in Secure Enclave, Android TEE/StrongBox, or TPM.
    pub hardware_backed: bool,
    /// `true` when held in discrete StrongBox / Secure Enclave hardware.
    pub strong_box: bool,
}

impl KeyInfo {
    pub fn flags(&self) -> u64 {
        u64::from(self.hardware_backed) | (u64::from(self.strong_box) << 1)
    }
}

/// Typed error returned by native secret and hardware-key operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretError {
    pub code: &'static str,
    pub message: String,
}

impl SecretError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn from_store_cause(cause: String) -> Self {
        let code = if cause.starts_with("secret EPRESENCE") {
            "E_PRESENCE"
        } else if cause.starts_with("secret ECANCELED") || cause.contains("UserCancelled") {
            "E_CANCELLED"
        } else if cause.starts_with("secret EUNAVAILABLE_LOCKED") {
            "E_LOCKED"
        } else if cause.starts_with("secret EINVAL") {
            "E_INVALID"
        } else {
            "E_UNAVAILABLE"
        };
        Self::new(code, cause)
    }
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for SecretError {}

/// Platform secret store supporting arbitrary byte values and store choices.
pub trait NativeSecretStore: Send + Sync {
    fn read(&self, name: &str, options: &SecretOptions) -> Result<Option<Vec<u8>>, SecretError>;
    fn write(&self, name: &str, value: &[u8], options: &SecretOptions) -> Result<(), SecretError>;
    fn delete(&self, name: &str, options: &SecretOptions) -> Result<(), SecretError>;
    fn cancel_request(&self, _opening: u64, _request: u64) {}
    fn cancel_opening(&self, _opening: u64) {}
}

/// Platform store for keys that never leave secure hardware (Secure Enclave, Android Keystore
/// with StrongBox where it exists, TPM where available).
pub trait HardwareKeyStore: Send + Sync {
    fn make(&self, name: &str, options: &KeyOptions) -> Result<KeyInfo, SecretError>;
    fn public_key(&self, name: &str, options: &KeyOptions) -> Result<Option<KeyInfo>, SecretError>;
    fn sign(&self, name: &str, data: &[u8], options: &KeyOptions) -> Result<Vec<u8>, SecretError>;
    fn decrypt(
        &self,
        name: &str,
        ciphertext: &[u8],
        options: &KeyOptions,
    ) -> Result<Vec<u8>, SecretError>;
    fn agree(
        &self,
        name: &str,
        peer_public_key: &[u8],
        options: &KeyOptions,
    ) -> Result<Vec<u8>, SecretError>;
    fn delete(&self, name: &str, options: &KeyOptions) -> Result<(), SecretError>;
    fn cancel_request(&self, _opening: u64, _request: u64) {}
    fn cancel_opening(&self, _opening: u64) {}
}

/// Fallback hardware-key backend for hosts without a hardware-key implementation yet.
pub struct UnsupportedHardwareKeys {
    reason: String,
}

impl UnsupportedHardwareKeys {
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }

    fn err(&self) -> SecretError {
        SecretError::new("E_UNSUPPORTED", self.reason.clone())
    }
}

impl HardwareKeyStore for UnsupportedHardwareKeys {
    fn make(&self, _: &str, _: &KeyOptions) -> Result<KeyInfo, SecretError> {
        Err(self.err())
    }
    fn public_key(&self, _: &str, _: &KeyOptions) -> Result<Option<KeyInfo>, SecretError> {
        Err(self.err())
    }
    fn sign(&self, _: &str, _: &[u8], _: &KeyOptions) -> Result<Vec<u8>, SecretError> {
        Err(self.err())
    }
    fn decrypt(&self, _: &str, _: &[u8], _: &KeyOptions) -> Result<Vec<u8>, SecretError> {
        Err(self.err())
    }
    fn agree(&self, _: &str, _: &[u8], _: &KeyOptions) -> Result<Vec<u8>, SecretError> {
        Err(self.err())
    }
    fn delete(&self, _: &str, _: &KeyOptions) -> Result<(), SecretError> {
        Err(self.err())
    }
}

/// Wraps an existing UTF-8 [`SecretStore`] as a [`NativeSecretStore`], base64-encoding arbitrary
/// binary payloads when non-UTF-8 (used by hostless `exact test`).
pub struct CompatSecretStore<S>(pub S);

impl<S: SecretStore> NativeSecretStore for CompatSecretStore<S> {
    fn read(&self, name: &str, _: &SecretOptions) -> Result<Option<Vec<u8>>, SecretError> {
        let raw = self.0.read(name).map_err(SecretError::from_store_cause)?;
        Ok(raw.map(decode_compat))
    }

    fn write(&self, name: &str, value: &[u8], _: &SecretOptions) -> Result<(), SecretError> {
        let encoded = encode_compat(value);
        let ok = self
            .0
            .write(name, None, Some(&encoded))
            .map_err(SecretError::from_store_cause)?;
        if !ok {
            return Err(SecretError::new("E_CHANGED", "secret changed concurrently"));
        }
        Ok(())
    }

    fn delete(&self, name: &str, _: &SecretOptions) -> Result<(), SecretError> {
        let _ = self
            .0
            .write(name, None, None)
            .map_err(SecretError::from_store_cause)?;
        Ok(())
    }
}

const BIN_PREFIX: &str = "\u{0}exact-hex:";

fn encode_compat(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        if !text.starts_with(BIN_PREFIX) {
            return text.to_owned();
        }
    }
    let mut out = String::with_capacity(BIN_PREFIX.len() + bytes.len() * 2);
    out.push_str(BIN_PREFIX);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn decode_compat(text: String) -> Vec<u8> {
    let Some(hex) = text.strip_prefix(BIN_PREFIX) else {
        return text.into_bytes();
    };
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = hex_nibble(pair[0]);
        let lo = hex_nibble(pair[1]);
        if let (Some(hi), Some(lo)) = (hi, lo) {
            out.push((hi << 4) | lo);
        }
    }
    out
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Grant-checked facade over a host's [`NativeSecretStore`] and [`HardwareKeyStore`].
/// Enforces `secret.keep` grants from `app.json` and reserves `auth.secret` / `exact.presence.*`.
pub struct GrantedSecrets {
    grants: GrantSet,
    reserved: BTreeSet<String>,
    secrets: Arc<dyn NativeSecretStore>,
    keys: Arc<dyn HardwareKeyStore>,
}

impl GrantedSecrets {
    pub fn new(
        grants_spec: &str,
        reserved: BTreeSet<String>,
        secrets: Arc<dyn NativeSecretStore>,
        keys: Arc<dyn HardwareKeyStore>,
    ) -> Result<Self, String> {
        let kept_lines: Vec<&str> = grants_spec
            .lines()
            .filter(|line| line.split_whitespace().next() == Some("secret.keep"))
            .collect();
        let grants = GrantSet::parse(&kept_lines.join("\n"))?;
        Ok(Self {
            grants,
            reserved,
            secrets,
            keys,
        })
    }

    fn admit(&self, name: &str) -> Result<(), SecretError> {
        if !exact_grants::valid_name(name) {
            return Err(SecretError::new(
                "E_INVALID",
                format!("`{name}` is not a valid secret name ([a-z0-9._-]{{1,64}})"),
            ));
        }
        if name.starts_with(PRESENCE_PREFIX) || self.reserved.contains(name) {
            return Err(SecretError::new(
                "E_DENIED",
                format!(
                    "`{name}` is reserved for Exact's account door; declare a separate secret.keep name"
                ),
            ));
        }
        if !self.grants.permits(&Operation::SecretKeep {
            name: name.to_owned(),
        }) {
            return Err(SecretError::new(
                "E_DENIED",
                format!("`{name}` has no `secret.keep {name}` grant in app.json"),
            ));
        }
        Ok(())
    }

    pub fn read(
        &self,
        name: &str,
        options: &SecretOptions,
    ) -> Result<Option<Vec<u8>>, SecretError> {
        self.admit(name)?;
        self.secrets.read(name, options)
    }

    pub fn write(
        &self,
        name: &str,
        value: &[u8],
        options: &SecretOptions,
    ) -> Result<(), SecretError> {
        self.admit(name)?;
        self.secrets.write(name, value, options)
    }

    pub fn delete(&self, name: &str, options: &SecretOptions) -> Result<(), SecretError> {
        self.admit(name)?;
        self.secrets.delete(name, options)
    }

    pub fn key_make(&self, name: &str, options: &KeyOptions) -> Result<KeyInfo, SecretError> {
        self.admit(name)?;
        self.keys.make(name, options)
    }

    pub fn key_public(
        &self,
        name: &str,
        options: &KeyOptions,
    ) -> Result<Option<KeyInfo>, SecretError> {
        self.admit(name)?;
        self.keys.public_key(name, options)
    }

    pub fn key_sign(
        &self,
        name: &str,
        data: &[u8],
        options: &KeyOptions,
    ) -> Result<Vec<u8>, SecretError> {
        self.admit(name)?;
        self.keys.sign(name, data, options)
    }

    pub fn key_decrypt(
        &self,
        name: &str,
        ciphertext: &[u8],
        options: &KeyOptions,
    ) -> Result<Vec<u8>, SecretError> {
        self.admit(name)?;
        self.keys.decrypt(name, ciphertext, options)
    }

    pub fn key_agree(
        &self,
        name: &str,
        peer_public_key: &[u8],
        options: &KeyOptions,
    ) -> Result<Vec<u8>, SecretError> {
        self.admit(name)?;
        self.keys.agree(name, peer_public_key, options)
    }

    pub fn key_delete(&self, name: &str, options: &KeyOptions) -> Result<(), SecretError> {
        self.admit(name)?;
        self.keys.delete(name, options)
    }

    /// Cancels an active interactive unlock prompt belonging to `(opening, request)`.
    pub fn cancel_request(&self, opening: u64, request: u64) {
        self.secrets.cancel_request(opening, request);
        self.keys.cancel_request(opening, request);
    }

    /// Cancels all active interactive unlock prompts belonging to `opening`.
    pub fn cancel_opening(&self, opening: u64) {
        self.secrets.cancel_opening(opening);
        self.keys.cancel_opening(opening);
    }
}
