//! Apple Secure Enclave P-256 hardware keys (`kSecAttrTokenIDSecureEnclave`) for compiled app
//! code (LLP 1279 step 5).
//!
//! Private key material never leaves the Secure Enclave. Supports `make`, `public_key` (65-byte
//! uncompressed X9.63), `sign` (ECDSA-SHA256 ASN.1 DER), `decrypt`
//! (`eciesEncryptionStandardX963SHA256AESGCM`), `agree` (ECDH), and `delete`.

use crate::native_secrets::{
    LaAuthHost, Owned, cf_data, cf_dict, cf_string, make_access_control, map_os_status,
    unlock_flags,
};
use exact_service_secrets::native::{
    Accessible, HardwareKeyStore, KeyInfo, KeyOptions, SecretError, UnlockPolicy,
};
use std::ffi::c_void;
use std::ptr::null;
use std::sync::Arc;

type CFTypeRef = *const c_void;
type CFIndex = isize;

const K_SEC_ACCESS_CONTROL_PRIVATE_KEY_USAGE: usize = 1 << 30;
const CF_NUMBER_SINT32: i32 = 3;
const SUCCESS: i32 = 0;

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFBooleanTrue: CFTypeRef;
    fn CFNumberCreate(alloc: CFTypeRef, kind: i32, value: *const c_void) -> CFTypeRef;
    fn CFDataGetLength(data: CFTypeRef) -> CFIndex;
    fn CFDataGetBytePtr(data: CFTypeRef) -> *const u8;
    fn CFErrorGetCode(err: CFTypeRef) -> CFIndex;
    fn CFErrorCopyDescription(err: CFTypeRef) -> CFTypeRef;
    fn CFStringGetCString(s: CFTypeRef, buf: *mut u8, size: CFIndex, encoding: u32) -> u8;
    fn CFDictionaryGetValue(dictionary: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
    fn CFEqual(first: CFTypeRef, second: CFTypeRef) -> u8;
}

#[link(name = "Security", kind = "framework")]
extern "C" {
    static kSecClass: CFTypeRef;
    static kSecClassKey: CFTypeRef;
    static kSecAttrKeyType: CFTypeRef;
    static kSecAttrKeyTypeECSECPrimeRandom: CFTypeRef;
    static kSecAttrKeyClass: CFTypeRef;
    static kSecAttrKeyClassPublic: CFTypeRef;
    static kSecAttrKeyClassPrivate: CFTypeRef;
    static kSecAttrKeySizeInBits: CFTypeRef;
    static kSecAttrTokenID: CFTypeRef;
    static kSecAttrTokenIDSecureEnclave: CFTypeRef;
    static kSecAttrIsPermanent: CFTypeRef;
    static kSecAttrApplicationTag: CFTypeRef;
    static kSecAttrAccessControl: CFTypeRef;
    static kSecAttrAccessGroup: CFTypeRef;
    static kSecPrivateKeyAttrs: CFTypeRef;
    static kSecUseAuthenticationContext: CFTypeRef;
    static kSecUseDataProtectionKeychain: CFTypeRef;
    static kSecReturnRef: CFTypeRef;
    static kSecMatchLimit: CFTypeRef;
    static kSecMatchLimitOne: CFTypeRef;

    static kSecKeyAlgorithmECDSASignatureMessageX962SHA256: CFTypeRef;
    static kSecKeyAlgorithmECIESEncryptionStandardX963SHA256AESGCM: CFTypeRef;
    static kSecKeyAlgorithmECDHKeyExchangeStandard: CFTypeRef;

    fn SecKeyCreateRandomKey(parameters: CFTypeRef, error: *mut CFTypeRef) -> CFTypeRef;
    fn SecKeyCreateWithData(
        key_data: CFTypeRef,
        attributes: CFTypeRef,
        error: *mut CFTypeRef,
    ) -> CFTypeRef;
    fn SecKeyCopyPublicKey(key: CFTypeRef) -> CFTypeRef;
    fn SecKeyCopyAttributes(key: CFTypeRef) -> CFTypeRef;
    fn SecKeyCopyExternalRepresentation(key: CFTypeRef, error: *mut CFTypeRef) -> CFTypeRef;
    fn SecKeyCreateSignature(
        key: CFTypeRef,
        algorithm: CFTypeRef,
        data_to_sign: CFTypeRef,
        error: *mut CFTypeRef,
    ) -> CFTypeRef;
    fn SecKeyCreateDecryptedData(
        key: CFTypeRef,
        algorithm: CFTypeRef,
        ciphertext: CFTypeRef,
        error: *mut CFTypeRef,
    ) -> CFTypeRef;
    fn SecKeyCopyKeyExchangeResult(
        private_key: CFTypeRef,
        algorithm: CFTypeRef,
        public_key: CFTypeRef,
        parameters: CFTypeRef,
        error: *mut CFTypeRef,
    ) -> CFTypeRef;
    fn SecItemCopyMatching(query: CFTypeRef, result: *mut CFTypeRef) -> i32;
    fn SecItemDelete(query: CFTypeRef) -> i32;
}

fn cf_i32(value: i32) -> Owned {
    // SAFETY: `value` lives on stack across `CFNumberCreate`.
    Owned(unsafe { CFNumberCreate(null(), CF_NUMBER_SINT32, (&value as *const i32).cast()) })
}

fn read_cf_data(data: &Owned) -> Vec<u8> {
    // SAFETY: `data.0` is a non-null CFDataRef.
    unsafe {
        let len = CFDataGetLength(data.0) as usize;
        if len == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(CFDataGetBytePtr(data.0), len).to_vec()
        }
    }
}

fn cf_error(err: CFTypeRef, op: &str) -> SecretError {
    if err.is_null() {
        return SecretError::new("E_ENCLAVE", format!("{op} failed"));
    }
    let owned = Owned(err);
    // SAFETY: `owned.0` is a live CFErrorRef.
    let code = unsafe { CFErrorGetCode(owned.0) } as i32;
    let desc = unsafe {
        let s = Owned(CFErrorCopyDescription(owned.0));
        let mut buf = [0u8; 512];
        if !s.0.is_null()
            && CFStringGetCString(s.0, buf.as_mut_ptr(), buf.len() as _, 0x0800_0100) != 0
        {
            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            String::from_utf8_lossy(&buf[..end]).into_owned()
        } else {
            format!("OSStatus {code}")
        }
    };
    let mut mapped = map_os_status(code, op);
    mapped.message = format!("{op}: {desc}");
    mapped
}

/// Apple Secure Enclave P-256 key store (with optional software Keychain fallback when
/// `!require_hardware` on simulators or unentitled hosts).
pub struct SecureEnclaveKeyStore {
    tag_prefix: String,
    default_access_group: Option<String>,
    la_host: Option<Arc<dyn LaAuthHost>>,
}

impl SecureEnclaveKeyStore {
    pub fn new(
        tag_prefix: impl Into<String>,
        default_access_group: Option<String>,
        la_host: Option<Arc<dyn LaAuthHost>>,
    ) -> Self {
        Self {
            tag_prefix: tag_prefix.into(),
            default_access_group,
            la_host,
        }
    }

    fn tag_bytes(&self, name: &str) -> Vec<u8> {
        format!("{}.{name}", self.tag_prefix).into_bytes()
    }

    fn effective_group<'a>(&'a self, options: &'a KeyOptions) -> Option<&'a str> {
        options
            .access_group
            .as_deref()
            .or(self.default_access_group.as_deref())
    }

    fn make_la_context(&self, options: &KeyOptions) -> Result<Option<Owned>, SecretError> {
        if options.unlock == UnlockPolicy::None && options.prompt.is_none() {
            return Ok(None);
        }
        if let Some(host) = &self.la_host {
            let (opening, request) = options.scope;
            let ptr =
                host.make_context(opening, request, options.unlock, options.prompt.as_deref())?;
            if !ptr.is_null() {
                return Ok(Some(Owned(ptr)));
            }
        }
        Ok(None)
    }

    fn is_secure_enclave(priv_key: &Owned) -> bool {
        // SAFETY: `priv_key.0` is a valid SecKeyRef.
        let attrs = Owned(unsafe { SecKeyCopyAttributes(priv_key.0) });
        if attrs.0.is_null() {
            return false;
        }
        unsafe {
            let token = CFDictionaryGetValue(attrs.0, kSecAttrTokenID);
            !token.is_null() && CFEqual(token, kSecAttrTokenIDSecureEnclave) != 0
        }
    }

    fn find_private_key(
        &self,
        name: &str,
        options: &KeyOptions,
    ) -> Result<Option<Owned>, SecretError> {
        let tag = cf_data(&self.tag_bytes(name));
        let group = self.effective_group(options).map(cf_string);
        let la = self.make_la_context(options)?;
        // SAFETY: Security framework constant statics.
        let mut pairs = unsafe {
            vec![
                (kSecClass, kSecClassKey),
                (kSecAttrKeyType, kSecAttrKeyTypeECSECPrimeRandom),
                (kSecAttrKeyClass, kSecAttrKeyClassPrivate),
                (kSecAttrApplicationTag, tag.0),
                (kSecUseDataProtectionKeychain, kCFBooleanTrue),
                (kSecReturnRef, kCFBooleanTrue),
                (kSecMatchLimit, kSecMatchLimitOne),
            ]
        };
        if let Some(g) = &group {
            pairs.push((unsafe { kSecAttrAccessGroup }, g.0));
        }
        if let Some(ctx) = &la {
            pairs.push((unsafe { kSecUseAuthenticationContext }, ctx.0));
        }
        let query = cf_dict(&pairs);
        let mut out: CFTypeRef = null();
        // SAFETY: `query` is a live CFDictionary.
        let st = unsafe { SecItemCopyMatching(query.0, &mut out) };
        if st == crate::ITEM_NOT_FOUND {
            return Ok(None);
        }
        if st != SUCCESS {
            return Err(map_os_status(st, "SecItemCopyMatching(key)"));
        }
        Ok(Some(Owned(out)))
    }

    fn export_public(priv_key: &Owned) -> Result<Vec<u8>, SecretError> {
        // SAFETY: `priv_key.0` is a valid SecKeyRef.
        let pub_key = Owned(unsafe { SecKeyCopyPublicKey(priv_key.0) });
        if pub_key.0.is_null() {
            return Err(SecretError::new(
                "E_ENCLAVE",
                "SecKeyCopyPublicKey returned null",
            ));
        }
        let mut err: CFTypeRef = null();
        let data = unsafe { SecKeyCopyExternalRepresentation(pub_key.0, &mut err) };
        if data.is_null() {
            return Err(cf_error(err, "SecKeyCopyExternalRepresentation"));
        }
        Ok(read_cf_data(&Owned(data)))
    }

    fn create_key(
        &self,
        name: &str,
        options: &KeyOptions,
        secure_enclave: bool,
    ) -> Result<Owned, SecretError> {
        let tag = cf_data(&self.tag_bytes(name));
        let group = self.effective_group(options).map(cf_string);
        let bits = cf_i32(256);
        let la = self.make_la_context(options)?;

        let mut flags = unlock_flags(options.unlock);
        if secure_enclave {
            flags |= K_SEC_ACCESS_CONTROL_PRIVATE_KEY_USAGE;
        }
        let ac = if flags != 0 {
            Some(make_access_control(
                Accessible::WhenUnlockedThisDeviceOnly,
                flags,
            )?)
        } else {
            None
        };

        let mut priv_pairs = unsafe {
            vec![
                (kSecAttrIsPermanent, kCFBooleanTrue),
                (kSecAttrApplicationTag, tag.0),
            ]
        };
        if let Some(control) = &ac {
            priv_pairs.push((unsafe { kSecAttrAccessControl }, control.0));
        }
        if let Some(g) = &group {
            priv_pairs.push((unsafe { kSecAttrAccessGroup }, g.0));
        }
        if let Some(ctx) = &la {
            priv_pairs.push((unsafe { kSecUseAuthenticationContext }, ctx.0));
        }
        let priv_attrs = cf_dict(&priv_pairs);

        let mut top_pairs = unsafe {
            vec![
                (kSecAttrKeyType, kSecAttrKeyTypeECSECPrimeRandom),
                (kSecAttrKeySizeInBits, bits.0),
                (kSecUseDataProtectionKeychain, kCFBooleanTrue),
                (kSecPrivateKeyAttrs, priv_attrs.0),
            ]
        };
        if secure_enclave {
            top_pairs.push((unsafe { kSecAttrTokenID }, unsafe {
                kSecAttrTokenIDSecureEnclave
            }));
        }
        let params = cf_dict(&top_pairs);
        let mut err: CFTypeRef = null();
        // SAFETY: `params` is a live CFDictionary.
        let key = unsafe { SecKeyCreateRandomKey(params.0, &mut err) };
        if key.is_null() {
            return Err(cf_error(err, "SecKeyCreateRandomKey"));
        }
        Ok(Owned(key))
    }
}

impl HardwareKeyStore for SecureEnclaveKeyStore {
    fn make(&self, name: &str, options: &KeyOptions) -> Result<KeyInfo, SecretError> {
        let _ = self.delete(name, options);
        let (key, hardware_backed) = match self.create_key(name, options, true) {
            Ok(key) => (key, true),
            Err(err) if !options.require_hardware => match self.create_key(name, options, false) {
                Ok(key) => (key, false),
                Err(_) => return Err(err),
            },
            Err(err) => return Err(err),
        };
        let public_key = Self::export_public(&key)?;
        Ok(KeyInfo {
            public_key,
            hardware_backed,
            strong_box: false,
        })
    }

    fn public_key(&self, name: &str, options: &KeyOptions) -> Result<Option<KeyInfo>, SecretError> {
        let Some(priv_key) = self.find_private_key(name, options)? else {
            return Ok(None);
        };
        let public_key = Self::export_public(&priv_key)?;
        Ok(Some(KeyInfo {
            public_key,
            hardware_backed: Self::is_secure_enclave(&priv_key),
            strong_box: false,
        }))
    }

    fn sign(&self, name: &str, data: &[u8], options: &KeyOptions) -> Result<Vec<u8>, SecretError> {
        let priv_key = self
            .find_private_key(name, options)?
            .ok_or_else(|| SecretError::new("E_NOT_FOUND", format!("key `{name}` not found")))?;
        let msg = cf_data(data);
        let mut err: CFTypeRef = null();
        // SAFETY: `priv_key.0` and `msg.0` are valid CF objects.
        let sig = unsafe {
            SecKeyCreateSignature(
                priv_key.0,
                kSecKeyAlgorithmECDSASignatureMessageX962SHA256,
                msg.0,
                &mut err,
            )
        };
        if sig.is_null() {
            return Err(cf_error(err, "SecKeyCreateSignature"));
        }
        Ok(read_cf_data(&Owned(sig)))
    }

    fn decrypt(
        &self,
        name: &str,
        ciphertext: &[u8],
        options: &KeyOptions,
    ) -> Result<Vec<u8>, SecretError> {
        let priv_key = self
            .find_private_key(name, options)?
            .ok_or_else(|| SecretError::new("E_NOT_FOUND", format!("key `{name}` not found")))?;
        let ct = cf_data(ciphertext);
        let mut err: CFTypeRef = null();
        // SAFETY: `priv_key.0` and `ct.0` are valid CF objects.
        let pt = unsafe {
            SecKeyCreateDecryptedData(
                priv_key.0,
                kSecKeyAlgorithmECIESEncryptionStandardX963SHA256AESGCM,
                ct.0,
                &mut err,
            )
        };
        if pt.is_null() {
            return Err(cf_error(err, "SecKeyCreateDecryptedData"));
        }
        Ok(read_cf_data(&Owned(pt)))
    }

    fn agree(
        &self,
        name: &str,
        peer_public_key: &[u8],
        options: &KeyOptions,
    ) -> Result<Vec<u8>, SecretError> {
        let priv_key = self
            .find_private_key(name, options)?
            .ok_or_else(|| SecretError::new("E_NOT_FOUND", format!("key `{name}` not found")))?;
        let peer_bytes = cf_data(peer_public_key);
        let bits = cf_i32(256);
        let peer_attrs = cf_dict(unsafe {
            &[
                (kSecAttrKeyType, kSecAttrKeyTypeECSECPrimeRandom),
                (kSecAttrKeyClass, kSecAttrKeyClassPublic),
                (kSecAttrKeySizeInBits, bits.0),
            ]
        });
        let mut err: CFTypeRef = null();
        // SAFETY: `peer_bytes.0` and `peer_attrs.0` are live CF objects.
        let peer_key = unsafe { SecKeyCreateWithData(peer_bytes.0, peer_attrs.0, &mut err) };
        if peer_key.is_null() {
            return Err(cf_error(err, "SecKeyCreateWithData(peer)"));
        }
        let peer_key = Owned(peer_key);
        let empty = cf_dict(&[]);
        // SAFETY: `priv_key.0` and `peer_key.0` are live SecKeyRefs.
        let shared = unsafe {
            SecKeyCopyKeyExchangeResult(
                priv_key.0,
                kSecKeyAlgorithmECDHKeyExchangeStandard,
                peer_key.0,
                empty.0,
                &mut err,
            )
        };
        if shared.is_null() {
            return Err(cf_error(err, "SecKeyCopyKeyExchangeResult"));
        }
        Ok(read_cf_data(&Owned(shared)))
    }

    fn delete(&self, name: &str, options: &KeyOptions) -> Result<(), SecretError> {
        let tag = cf_data(&self.tag_bytes(name));
        let group = self.effective_group(options).map(cf_string);
        let mut pairs = unsafe {
            vec![
                (kSecClass, kSecClassKey),
                (kSecAttrKeyType, kSecAttrKeyTypeECSECPrimeRandom),
                (kSecAttrApplicationTag, tag.0),
                (kSecUseDataProtectionKeychain, kCFBooleanTrue),
            ]
        };
        if let Some(g) = &group {
            pairs.push((unsafe { kSecAttrAccessGroup }, g.0));
        }
        let query = cf_dict(&pairs);
        // SAFETY: `query` is a live CFDictionary.
        let st = unsafe { SecItemDelete(query.0) };
        if st == SUCCESS || st == crate::ITEM_NOT_FOUND {
            Ok(())
        } else {
            Err(map_os_status(st, "SecItemDelete(key)"))
        }
    }

    fn cancel_request(&self, opening: u64, request: u64) {
        if let Some(host) = &self.la_host {
            host.cancel_request(opening, request);
        }
    }

    fn cancel_opening(&self, opening: u64) {
        if let Some(host) = &self.la_host {
            host.cancel_opening(opening);
        }
    }
}
