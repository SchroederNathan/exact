//! System secret store (`secret.keep` grants, arbitrary native byte size, accessibility,
//! biometric/passcode unlock prompts, and access groups) and hardware-backed keys (Secure
//! Enclave on Apple, StrongBox/TEE Android Keystore on Android) (LLP 1279 step 5).

use crate::{abi, runtime, value::Value, Error};

/// When a stored secret may be read relative to device lock state and backups.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Accessible {
    #[default]
    AfterFirstUnlockThisDeviceOnly,
    AfterFirstUnlock,
    WhenUnlockedThisDeviceOnly,
    WhenUnlocked,
    WhenPasscodeSetThisDeviceOnly,
}

impl Accessible {
    pub(crate) const fn wire(self) -> u8 {
        match self {
            Self::AfterFirstUnlockThisDeviceOnly => {
                abi::secret_accessible::AFTER_FIRST_UNLOCK_THIS_DEVICE_ONLY
            }
            Self::AfterFirstUnlock => abi::secret_accessible::AFTER_FIRST_UNLOCK,
            Self::WhenUnlockedThisDeviceOnly => {
                abi::secret_accessible::WHEN_UNLOCKED_THIS_DEVICE_ONLY
            }
            Self::WhenUnlocked => abi::secret_accessible::WHEN_UNLOCKED,
            Self::WhenPasscodeSetThisDeviceOnly => {
                abi::secret_accessible::WHEN_PASSCODE_SET_THIS_DEVICE_ONLY
            }
        }
    }
}

/// Interactive user presence required before reading a secret or using a hardware key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UnlockPolicy {
    #[default]
    None,
    UserPresence,
    BiometryAny,
    BiometryCurrentSet,
    DevicePasscode,
}

impl UnlockPolicy {
    pub(crate) const fn wire(self) -> u8 {
        match self {
            Self::None => abi::secret_unlock::NONE,
            Self::UserPresence => abi::secret_unlock::USER_PRESENCE,
            Self::BiometryAny => abi::secret_unlock::BIOMETRY_ANY,
            Self::BiometryCurrentSet => abi::secret_unlock::BIOMETRY_CURRENT_SET,
            Self::DevicePasscode => abi::secret_unlock::DEVICE_PASSCODE,
        }
    }
}

/// Full store options for [`read_with`], [`write_with`], and [`delete_with`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub accessible: Accessible,
    pub unlock: UnlockPolicy,
    pub prompt: Option<String>,
    pub access_group: Option<String>,
}

impl Options {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn accessible(mut self, accessible: Accessible) -> Self {
        self.accessible = accessible;
        self
    }

    pub fn unlock(mut self, unlock: UnlockPolicy) -> Self {
        self.unlock = unlock;
        self
    }

    pub fn prompt(mut self, words: impl Into<String>) -> Self {
        self.prompt = Some(words.into());
        self
    }

    pub fn access_group(mut self, group: impl Into<String>) -> Self {
        self.access_group = Some(group.into());
        self
    }

    fn encode(&self) -> Value {
        let opt_text = |s: &Option<String>| match s {
            Some(v) => Value::Option(Some(Box::new(Value::Text(v.clone())))),
            None => Value::Option(None),
        };
        Value::List(vec![
            Value::Number(f64::from(self.accessible.wire())),
            Value::Number(f64::from(self.unlock.wire())),
            opt_text(&self.prompt),
            opt_text(&self.access_group),
        ])
    }
}

/// Reads secret bytes for `key` with default store options.
pub async fn read(key: &str) -> Result<Option<Vec<u8>>, Error> {
    read_with(key, &Options::default()).await
}

/// Reads secret bytes for `key` with explicit store choices (prompt, unlock policy, access group).
pub async fn read_with(key: &str, options: &Options) -> Result<Option<Vec<u8>>, Error> {
    let (data, meta) = runtime::current(|rt| {
        rt.secret_op(
            abi::secret_action::READ,
            key.to_owned(),
            None,
            options.encode(),
        )
    })
    .await?;
    let found = matches!(meta, Value::Bool(true));
    Ok(if found {
        Some(data.unwrap_or_default())
    } else {
        None
    })
}

/// Reads a UTF-8 string secret for `key` with default options.
pub async fn read_string(key: &str) -> Result<Option<String>, Error> {
    read_string_with(key, &Options::default()).await
}

/// Reads a UTF-8 string secret for `key` with explicit store options.
pub async fn read_string_with(key: &str, options: &Options) -> Result<Option<String>, Error> {
    match read_with(key, options).await? {
        Some(bytes) => String::from_utf8(bytes)
            .map(Some)
            .map_err(|e| Error::code("E_UTF8", e.to_string())),
        None => Ok(None),
    }
}

/// Writes arbitrary secret bytes for `key` with default store options.
pub async fn write(key: &str, value: impl AsRef<[u8]>) -> Result<(), Error> {
    write_with(key, value, &Options::default()).await
}

/// Writes arbitrary secret bytes for `key` with explicit store choices.
pub async fn write_with(
    key: &str,
    value: impl AsRef<[u8]>,
    options: &Options,
) -> Result<(), Error> {
    let _ = runtime::current(|rt| {
        rt.secret_op(
            abi::secret_action::WRITE,
            key.to_owned(),
            Some(value.as_ref().to_vec()),
            options.encode(),
        )
    })
    .await?;
    Ok(())
}

/// Deletes `key` with default store options.
pub async fn delete(key: &str) -> Result<(), Error> {
    delete_with(key, &Options::default()).await
}

/// Deletes `key` with explicit store options (such as `access_group`).
pub async fn delete_with(key: &str, options: &Options) -> Result<(), Error> {
    let _ = runtime::current(|rt| {
        rt.secret_op(
            abi::secret_action::DELETE,
            key.to_owned(),
            None,
            options.encode(),
        )
    })
    .await?;
    Ok(())
}

/// Hardware-backed keys whose private key material never leaves secure hardware.
pub mod keys {
    use super::{Accessible, UnlockPolicy};
    use crate::{abi, runtime, value::Value, Error};

    /// Options for creating or using a hardware key (`P-256`).
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct KeyOptions {
        pub accessible: Accessible,
        pub unlock: UnlockPolicy,
        pub prompt: Option<String>,
        pub access_group: Option<String>,
        pub require_hardware: bool,
    }

    impl KeyOptions {
        pub fn new() -> Self {
            Self::default()
        }

        pub fn accessible(mut self, accessible: Accessible) -> Self {
            self.accessible = accessible;
            self
        }

        pub fn unlock(mut self, unlock: UnlockPolicy) -> Self {
            self.unlock = unlock;
            self
        }

        pub fn prompt(mut self, words: impl Into<String>) -> Self {
            self.prompt = Some(words.into());
            self
        }

        pub fn access_group(mut self, group: impl Into<String>) -> Self {
            self.access_group = Some(group.into());
            self
        }

        pub fn require_hardware(mut self, require: bool) -> Self {
            self.require_hardware = require;
            self
        }

        fn encode(&self) -> Value {
            let opt_text = |s: &Option<String>| match s {
                Some(v) => Value::Option(Some(Box::new(Value::Text(v.clone())))),
                None => Value::Option(None),
            };
            Value::List(vec![
                Value::Number(f64::from(self.accessible.wire())),
                Value::Number(f64::from(self.unlock.wire())),
                opt_text(&self.prompt),
                opt_text(&self.access_group),
                Value::Bool(self.require_hardware),
            ])
        }
    }

    /// Public key and hardware-backing details returned by [`make`] and [`public_key`].
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct KeyInfo {
        pub algorithm: String,
        /// Uncompressed X9.63 P-256 public key bytes (`0x04 || X || Y`, 65 bytes).
        pub public_key: Vec<u8>,
        pub hardware_backed: bool,
        pub strong_box: bool,
    }

    fn decode_key_info(meta: Value, data: Option<Vec<u8>>) -> Result<KeyInfo, Error> {
        let Value::List(mut items) = meta else {
            return Err(Error::code("E_PROTOCOL", "invalid key metadata"));
        };
        if items.len() != 3 {
            return Err(Error::code("E_PROTOCOL", "invalid key metadata length"));
        }
        let strong_box = matches!(items.pop(), Some(Value::Bool(true)));
        let hardware_backed = matches!(items.pop(), Some(Value::Bool(true)));
        let algorithm = match items.pop() {
            Some(Value::Text(s)) => s,
            _ => return Err(Error::code("E_PROTOCOL", "missing key algorithm")),
        };
        Ok(KeyInfo {
            algorithm,
            public_key: data.unwrap_or_default(),
            hardware_backed,
            strong_box,
        })
    }

    /// Creates a P-256 key pair in secure hardware under `name` (requires `secret.keep <name>`).
    pub async fn make(name: &str, options: &KeyOptions) -> Result<KeyInfo, Error> {
        let (data, meta) = runtime::current(|rt| {
            rt.secret_op(
                abi::secret_action::KEY_MAKE,
                name.to_owned(),
                None,
                options.encode(),
            )
        })
        .await?;
        decode_key_info(meta, data)
    }

    /// Reads the public key and hardware-backing metadata for `name` if it exists.
    pub async fn public_key(name: &str) -> Result<Option<KeyInfo>, Error> {
        public_key_with(name, &KeyOptions::default()).await
    }

    /// Reads the public key and hardware-backing metadata for `name` with explicit options.
    pub async fn public_key_with(
        name: &str,
        options: &KeyOptions,
    ) -> Result<Option<KeyInfo>, Error> {
        let (data, meta) = runtime::current(|rt| {
            rt.secret_op(
                abi::secret_action::KEY_PUBLIC,
                name.to_owned(),
                None,
                options.encode(),
            )
        })
        .await?;
        match meta {
            Value::Option(Some(inner)) => decode_key_info(*inner, data).map(Some),
            Value::Option(None) => Ok(None),
            other => decode_key_info(other, data).map(Some),
        }
    }

    /// Signs `data` with ECDSA-SHA256 inside secure hardware, returning ASN.1 DER signature bytes.
    pub async fn sign(name: &str, data: &[u8], options: &KeyOptions) -> Result<Vec<u8>, Error> {
        let (sig, _) = runtime::current(|rt| {
            rt.secret_op(
                abi::secret_action::KEY_SIGN,
                name.to_owned(),
                Some(data.to_vec()),
                options.encode(),
            )
        })
        .await?;
        Ok(sig.unwrap_or_default())
    }

    /// Decrypts ECIES (`eciesEncryptionStandardX963SHA256AESGCM`) ciphertext inside secure hardware.
    pub async fn decrypt(
        name: &str,
        ciphertext: &[u8],
        options: &KeyOptions,
    ) -> Result<Vec<u8>, Error> {
        let (plain, _) = runtime::current(|rt| {
            rt.secret_op(
                abi::secret_action::KEY_DECRYPT,
                name.to_owned(),
                Some(ciphertext.to_vec()),
                options.encode(),
            )
        })
        .await?;
        Ok(plain.unwrap_or_default())
    }

    /// Performs ECDH key agreement against a peer's 65-byte uncompressed X9.63 P-256 public key.
    pub async fn agree(
        name: &str,
        peer_public_key: &[u8],
        options: &KeyOptions,
    ) -> Result<Vec<u8>, Error> {
        let (shared, _) = runtime::current(|rt| {
            rt.secret_op(
                abi::secret_action::KEY_AGREE,
                name.to_owned(),
                Some(peer_public_key.to_vec()),
                options.encode(),
            )
        })
        .await?;
        Ok(shared.unwrap_or_default())
    }

    /// Deletes the hardware key named `name`.
    pub async fn delete(name: &str, options: &KeyOptions) -> Result<(), Error> {
        let _ = runtime::current(|rt| {
            rt.secret_op(
                abi::secret_action::KEY_DELETE,
                name.to_owned(),
                None,
                options.encode(),
            )
        })
        .await?;
        Ok(())
    }
}
