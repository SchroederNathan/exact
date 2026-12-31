//! Full Apple Keychain store for compiled app code (LLP 1279 step 5).
//!
//! Exposes all five `kSecAttrAccessible*` classes, `SecAccessControl` user presence / biometry /
//! passcode policies, custom `LAContext` prompt words, cross-app `kSecAttrAccessGroup` sharing,
//! and arbitrary value sizes with no Exact-imposed 64 KiB cap.

use exact_service_secrets::native::{
    Accessible, NativeSecretStore, SecretError, SecretOptions, UnlockPolicy,
};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::Arc;

type CFTypeRef = *const c_void;
type CFIndex = isize;

const UTF8: u32 = 0x0800_0100;
const SUCCESS: i32 = 0;

/// Per-session platform hook that creates retained `LAContext` instances configured with custom
/// `localizedReason` prompt words (released via `CFRelease` when dropped) and invalidates active
/// contexts when a call drops, the opening closes, or the session ends.
pub trait LaAuthHost: Send + Sync {
    fn make_context(
        &self,
        opening: u64,
        request: u64,
        policy: UnlockPolicy,
        prompt: Option<&str>,
    ) -> Result<*const c_void, SecretError>;

    fn cancel_request(&self, opening: u64, request: u64);
    fn cancel_opening(&self, opening: u64);
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    static kCFBooleanTrue: CFTypeRef;
    fn CFStringCreateWithBytes(
        alloc: CFTypeRef,
        bytes: *const u8,
        len: CFIndex,
        encoding: u32,
        external: u8,
    ) -> CFTypeRef;
    fn CFDataCreate(alloc: CFTypeRef, bytes: *const u8, len: CFIndex) -> CFTypeRef;
    fn CFDataGetLength(data: CFTypeRef) -> CFIndex;
    fn CFDataGetBytePtr(data: CFTypeRef) -> *const u8;
    fn CFDictionaryCreate(
        alloc: CFTypeRef,
        keys: *const CFTypeRef,
        values: *const CFTypeRef,
        count: CFIndex,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CFTypeRef;
    fn CFRelease(value: CFTypeRef);
}

#[link(name = "Security", kind = "framework")]
extern "C" {
    static kSecClass: CFTypeRef;
    static kSecClassGenericPassword: CFTypeRef;
    static kSecAttrService: CFTypeRef;
    static kSecAttrAccount: CFTypeRef;
    static kSecAttrAccessGroup: CFTypeRef;
    static kSecAttrAccessible: CFTypeRef;
    static kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly: CFTypeRef;
    static kSecAttrAccessibleAfterFirstUnlock: CFTypeRef;
    static kSecAttrAccessibleWhenUnlockedThisDeviceOnly: CFTypeRef;
    static kSecAttrAccessibleWhenUnlocked: CFTypeRef;
    static kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly: CFTypeRef;
    static kSecAttrAccessControl: CFTypeRef;
    static kSecUseAuthenticationContext: CFTypeRef;
    static kSecUseDataProtectionKeychain: CFTypeRef;
    static kSecValueData: CFTypeRef;
    static kSecReturnData: CFTypeRef;
    static kSecMatchLimit: CFTypeRef;
    static kSecMatchLimitOne: CFTypeRef;
    fn SecItemCopyMatching(query: CFTypeRef, result: *mut CFTypeRef) -> i32;
    fn SecItemAdd(attributes: CFTypeRef, result: *mut CFTypeRef) -> i32;
    fn SecItemUpdate(query: CFTypeRef, attributes: CFTypeRef) -> i32;
    fn SecItemDelete(query: CFTypeRef) -> i32;
    fn SecAccessControlCreateWithFlags(
        alloc: CFTypeRef,
        protection: CFTypeRef,
        flags: usize,
        error: *mut CFTypeRef,
    ) -> CFTypeRef;
}

pub(crate) struct Owned(pub(crate) CFTypeRef);

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `Owned` holds one retained CoreFoundation reference.
            unsafe { CFRelease(self.0) };
        }
    }
}

pub(crate) fn cf_string(text: &str) -> Owned {
    // SAFETY: `text` bytes are valid UTF-8 for their length.
    Owned(unsafe { CFStringCreateWithBytes(null(), text.as_ptr(), text.len() as _, UTF8, 0) })
}

pub(crate) fn cf_data(bytes: &[u8]) -> Owned {
    // SAFETY: `bytes` slice is valid for its length.
    Owned(unsafe { CFDataCreate(null(), bytes.as_ptr(), bytes.len() as _) })
}

pub(crate) fn cf_dict(pairs: &[(CFTypeRef, CFTypeRef)]) -> Owned {
    let (keys, values): (Vec<_>, Vec<_>) = pairs.iter().copied().unzip();
    // SAFETY: keys and values hold `pairs.len()` live CFTypeRefs retained by CFDictionaryCreate.
    Owned(unsafe {
        CFDictionaryCreate(
            null(),
            keys.as_ptr(),
            values.as_ptr(),
            pairs.len() as _,
            &kCFTypeDictionaryKeyCallBacks,
            &kCFTypeDictionaryValueCallBacks,
        )
    })
}

pub(crate) fn accessible_ref(acc: Accessible) -> CFTypeRef {
    // SAFETY: immutable Security framework statics.
    unsafe {
        match acc {
            Accessible::AfterFirstUnlockThisDeviceOnly => {
                kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            }
            Accessible::AfterFirstUnlock => kSecAttrAccessibleAfterFirstUnlock,
            Accessible::WhenUnlockedThisDeviceOnly => kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
            Accessible::WhenUnlocked => kSecAttrAccessibleWhenUnlocked,
            Accessible::WhenPasscodeSetThisDeviceOnly => {
                kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly
            }
        }
    }
}

pub(crate) fn unlock_flags(policy: UnlockPolicy) -> usize {
    match policy {
        UnlockPolicy::None => 0,
        UnlockPolicy::UserPresence => 1 << 0, // kSecAccessControlUserPresence
        UnlockPolicy::BiometryAny => 1 << 1,  // kSecAccessControlBiometryAny
        UnlockPolicy::BiometryCurrentSet => 1 << 3, // kSecAccessControlBiometryCurrentSet
        UnlockPolicy::DevicePasscode => 1 << 4, // kSecAccessControlDevicePasscode
    }
}

pub(crate) fn make_access_control(acc: Accessible, flags: usize) -> Result<Owned, SecretError> {
    let mut err: CFTypeRef = null();
    // SAFETY: `accessible_ref(acc)` is a valid constant protection class.
    let ac =
        unsafe { SecAccessControlCreateWithFlags(null(), accessible_ref(acc), flags, &mut err) };
    drop(Owned(err));
    if ac.is_null() {
        return Err(SecretError::new(
            "E_ACCESS_CONTROL",
            "SecAccessControlCreateWithFlags rejected the requested protection flags",
        ));
    }
    Ok(Owned(ac))
}

pub(crate) fn map_os_status(status: i32, op: &str) -> SecretError {
    match status {
        crate::USER_CANCELED => SecretError::new(
            "E_USER_CANCELLED",
            format!("{op}: user cancelled authentication"),
        ),
        crate::AUTH_FAILED => {
            SecretError::new("E_AUTH_FAILED", format!("{op}: authentication failed"))
        }
        crate::INTERACTION_NOT_ALLOWED => SecretError::new(
            "E_LOCKED",
            format!("{op}: keychain locked or interaction disallowed"),
        ),
        crate::MISSING_ENTITLEMENT => SecretError::new(
            "E_MISSING_ENTITLEMENT",
            format!("{op}: missing Apple Keychain entitlement (-34018)"),
        ),
        crate::ITEM_NOT_FOUND => SecretError::new("E_NOT_FOUND", format!("{op}: item not found")),
        other => SecretError::new("E_KEYCHAIN", format!("{op}: Keychain OSStatus {other}")),
    }
}

/// Direct Data Protection Keychain store backing `exact_app::secrets`.
pub struct AppleNativeSecretStore {
    service: String,
    default_access_group: Option<String>,
    la_host: Option<Arc<dyn LaAuthHost>>,
}

impl AppleNativeSecretStore {
    pub fn new(
        service: impl Into<String>,
        default_access_group: Option<String>,
        la_host: Option<Arc<dyn LaAuthHost>>,
    ) -> Self {
        Self {
            service: service.into(),
            default_access_group,
            la_host,
        }
    }

    fn effective_group<'a>(&'a self, options: &'a SecretOptions) -> Option<&'a str> {
        options
            .access_group
            .as_deref()
            .or(self.default_access_group.as_deref())
    }

    fn make_la_context(&self, options: &SecretOptions) -> Result<Option<Owned>, SecretError> {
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
}

impl NativeSecretStore for AppleNativeSecretStore {
    fn read(&self, name: &str, options: &SecretOptions) -> Result<Option<Vec<u8>>, SecretError> {
        let svc = cf_string(&self.service);
        let acct = cf_string(name);
        let group = self.effective_group(options).map(cf_string);
        let la = self.make_la_context(options)?;

        // SAFETY: Security framework constant statics.
        let mut pairs = unsafe {
            vec![
                (kSecClass, kSecClassGenericPassword),
                (kSecAttrService, svc.0),
                (kSecAttrAccount, acct.0),
                (kSecUseDataProtectionKeychain, kCFBooleanTrue),
                (kSecReturnData, kCFBooleanTrue),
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
        let mut found: CFTypeRef = null();
        // SAFETY: `query` is a live CFDictionary.
        let status = unsafe { SecItemCopyMatching(query.0, &mut found) };
        if status == crate::ITEM_NOT_FOUND {
            return Ok(None);
        }
        if status != SUCCESS {
            return Err(map_os_status(status, "SecItemCopyMatching"));
        }
        let data = Owned(found);
        // SAFETY: `data` is a CFDataRef returned by `SecItemCopyMatching`.
        let bytes = unsafe {
            let len = CFDataGetLength(data.0) as usize;
            if len == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(CFDataGetBytePtr(data.0), len).to_vec()
            }
        };
        Ok(Some(bytes))
    }

    fn write(&self, name: &str, value: &[u8], options: &SecretOptions) -> Result<(), SecretError> {
        let svc = cf_string(&self.service);
        let acct = cf_string(name);
        let group = self.effective_group(options).map(cf_string);
        let val = cf_data(value);
        let la = self.make_la_context(options)?;

        let flags = unlock_flags(options.unlock);
        let ac = if flags != 0 {
            Some(make_access_control(options.accessible, flags)?)
        } else {
            None
        };

        // When changing access control or replacing a protected item, delete-then-add ensures the
        // new `SecAccessControl` / `kSecAttrAccessible` takes effect cleanly.
        if ac.is_some() {
            let _ = self.delete(name, options);
        } else {
            let mut q_pairs = unsafe {
                vec![
                    (kSecClass, kSecClassGenericPassword),
                    (kSecAttrService, svc.0),
                    (kSecAttrAccount, acct.0),
                    (kSecUseDataProtectionKeychain, kCFBooleanTrue),
                ]
            };
            if let Some(g) = &group {
                q_pairs.push((unsafe { kSecAttrAccessGroup }, g.0));
            }
            if let Some(ctx) = &la {
                q_pairs.push((unsafe { kSecUseAuthenticationContext }, ctx.0));
            }
            let query = cf_dict(&q_pairs);
            let update = cf_dict(unsafe {
                &[
                    (kSecValueData, val.0),
                    (kSecAttrAccessible, accessible_ref(options.accessible)),
                ]
            });
            let st = unsafe { SecItemUpdate(query.0, update.0) };
            if st == SUCCESS {
                return Ok(());
            }
            if st != crate::ITEM_NOT_FOUND {
                return Err(map_os_status(st, "SecItemUpdate"));
            }
        }

        let mut add_pairs = unsafe {
            vec![
                (kSecClass, kSecClassGenericPassword),
                (kSecAttrService, svc.0),
                (kSecAttrAccount, acct.0),
                (kSecUseDataProtectionKeychain, kCFBooleanTrue),
                (kSecValueData, val.0),
            ]
        };
        if let Some(g) = &group {
            add_pairs.push((unsafe { kSecAttrAccessGroup }, g.0));
        }
        if let Some(control) = &ac {
            add_pairs.push((unsafe { kSecAttrAccessControl }, control.0));
        } else {
            add_pairs.push((
                unsafe { kSecAttrAccessible },
                accessible_ref(options.accessible),
            ));
        }
        if let Some(ctx) = &la {
            add_pairs.push((unsafe { kSecUseAuthenticationContext }, ctx.0));
        }
        let attrs = cf_dict(&add_pairs);
        // SAFETY: `attrs` is a live CFDictionary.
        let st = unsafe { SecItemAdd(attrs.0, null_mut()) };
        if st == SUCCESS {
            Ok(())
        } else {
            Err(map_os_status(st, "SecItemAdd"))
        }
    }

    fn delete(&self, name: &str, options: &SecretOptions) -> Result<(), SecretError> {
        let svc = cf_string(&self.service);
        let acct = cf_string(name);
        let group = self.effective_group(options).map(cf_string);
        let mut pairs = unsafe {
            vec![
                (kSecClass, kSecClassGenericPassword),
                (kSecAttrService, svc.0),
                (kSecAttrAccount, acct.0),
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
            Err(map_os_status(st, "SecItemDelete"))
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
