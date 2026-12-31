//! The Security framework behind [`SecOps`]. Every query names the data protection Keychain,
//! never the login Keychain. An unentitled Mac app can see `errSecItemNotFound` on a read
//! before `errSecMissingEntitlement` on an add.

use crate::{Accessible, Guard, Item, Protection, SecOps};
use std::ffi::c_void;
use std::ptr::null;

type CFTypeRef = *const c_void;
type CFIndex = isize;

const UTF8: u32 = 0x0800_0100;
const SUCCESS: i32 = 0;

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
    fn CFEqual(first: CFTypeRef, second: CFTypeRef) -> u8;
    #[cfg(test)]
    fn CFDictionaryGetCount(dictionary: CFTypeRef) -> CFIndex;
    fn CFDictionaryGetValue(dictionary: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
}

#[link(name = "Security", kind = "framework")]
extern "C" {
    static kSecClass: CFTypeRef;
    static kSecClassGenericPassword: CFTypeRef;
    static kSecAttrService: CFTypeRef;
    static kSecAttrAccount: CFTypeRef;
    static kSecAttrAccessible: CFTypeRef;
    static kSecAttrAccessibleWhenUnlocked: CFTypeRef;
    static kSecReturnAttributes: CFTypeRef;
    static kSecAttrAccessGroup: CFTypeRef;
    static kSecUseAuthenticationUI: CFTypeRef;
    static kSecUseAuthenticationUIFail: CFTypeRef;
    static kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly: CFTypeRef;
    static kSecAttrAccessibleWhenUnlockedThisDeviceOnly: CFTypeRef;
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

/// `errSecParam`: the access control could not be made.
const PARAM: i32 = -50;

/// A Core Foundation object this module created, released when it drops.
struct Owned(CFTypeRef);

impl Owned {
    /// SAFETY: self is an attributes dictionary and key is a live CFString.
    unsafe fn get(&self, key: CFTypeRef) -> Result<CFTypeRef, i32> {
        // SAFETY: the caller supplies a dictionary and a live key.
        let value = unsafe { CFDictionaryGetValue(self.0, key) };
        (!value.is_null()).then_some(value).ok_or(PARAM)
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `Owned` holds the one reference its create call returned.
            unsafe { CFRelease(self.0) }
        }
    }
}

fn string(text: &str) -> Owned {
    // SAFETY: the bytes are valid for their length; the result is owned.
    Owned(unsafe { CFStringCreateWithBytes(null(), text.as_ptr(), text.len() as _, UTF8, 0) })
}

fn data(bytes: &[u8]) -> Owned {
    // SAFETY: the bytes are valid for their length; the result is owned.
    Owned(unsafe { CFDataCreate(null(), bytes.as_ptr(), bytes.len() as _) })
}

fn dictionary(pairs: &[(CFTypeRef, CFTypeRef)]) -> Owned {
    let (keys, values): (Vec<_>, Vec<_>) = pairs.iter().copied().unzip();
    // SAFETY: both arrays hold `pairs.len()` live objects, which the dictionary retains.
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

fn status(code: i32) -> Result<(), i32> {
    if code == SUCCESS {
        Ok(())
    } else {
        Err(code)
    }
}

/// What an update writes: the value, and the protection class an add gives, so an item made
/// earlier under a class that migrates to another device takes this one with its new value.
fn change(value: &Owned) -> Owned {
    // SAFETY: the framework's constants are immutable statics.
    dictionary(unsafe {
        &[
            (kSecValueData, value.0),
            (
                kSecAttrAccessible,
                kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
            ),
        ]
    })
}

/// Updates `item` to `bytes` through `call`, which takes the query and the attributes as
/// `SecItemUpdate` does, both live for the call.
fn update_with(
    scope: &Scope,
    item: Item,
    bytes: &[u8],
    call: impl FnOnce(CFTypeRef, CFTypeRef) -> i32,
) -> Result<(), i32> {
    let value = data(bytes);
    let query = scope.query(item, &[]);
    let change = change(&value);
    status(call(query.0, change.0))
}

/// Match the class we inspected so a refresh cannot relax a stricter item.
/// A class that allows device transfer becomes its device-only counterpart.
fn refresh_with(
    item: Item,
    bytes: &[u8],
    attributes: &Owned,
    call: impl FnOnce(CFTypeRef, CFTypeRef) -> i32,
) -> Result<(), i32> {
    let value = data(bytes);
    // SAFETY: the dictionary retains the item's class throughout the call.
    unsafe {
        let class = attributes.get(kSecAttrAccessible)?;
        let query = scoped_query(item, attributes, &[(kSecAttrAccessible, class)])?;
        let change = if CFEqual(class, kSecAttrAccessibleWhenUnlocked) != 0 {
            dictionary(&[
                (kSecValueData, value.0),
                (
                    kSecAttrAccessible,
                    kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
                ),
            ])
        } else if CFEqual(class, kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly) != 0
            || CFEqual(class, kSecAttrAccessibleWhenUnlockedThisDeviceOnly) != 0
            || CFEqual(class, kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly) != 0
        {
            dictionary(&[(kSecValueData, value.0)])
        } else {
            change(&value)
        };
        status(call(query.0, change.0))
    }
}

/// The store creates its unlock marker in the app's default access group. An
/// unscoped update or deletion would also change items in shared groups.
fn scoped_query(
    item: Item,
    attributes: &Owned,
    extra: &[(CFTypeRef, CFTypeRef)],
) -> Result<Owned, i32> {
    // SAFETY: the attributes own the group until the query retains it.
    let mut pairs = unsafe {
        vec![
            (kSecAttrAccessGroup, attributes.get(kSecAttrAccessGroup)?),
            (kSecUseAuthenticationUI, kSecUseAuthenticationUIFail),
        ]
    };
    pairs.extend_from_slice(extra);
    Ok(Security::query(item, &pairs))
}

fn move_with(
    item: Item,
    marker: &Owned,
    service: &str,
    call: impl FnOnce(CFTypeRef, CFTypeRef) -> i32,
) -> Result<(), i32> {
    let query = scoped_query(item, marker, &[])?;
    let service = string(service);
    // SAFETY: the key is a framework constant.
    let change = dictionary(unsafe { &[(kSecAttrService, service.0)] });
    status(call(query.0, change.0))
}

/// The `kSecAttrAccessible` value of `accessible`.
fn accessible(accessible: Accessible) -> CFTypeRef {
    // SAFETY: the framework's constants are immutable statics.
    unsafe {
        match accessible {
            Accessible::AfterFirstUnlock => kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
            Accessible::WhenUnlocked => kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
            Accessible::WhenPasscodeSet => kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly,
        }
    }
}

impl Protection {
    /// Create a retained SecAccessControl for the prompt or the new item.
    pub fn access_control(self) -> Result<*const c_void, i32> {
        let mut error: CFTypeRef = null();
        let flags = self.flags as usize;
        // SAFETY: the protection is a framework constant; a failure returns null and an owned error.
        let control = unsafe {
            SecAccessControlCreateWithFlags(null(), accessible(self.accessible), flags, &mut error)
        };
        drop(Owned(error));
        if control.is_null() {
            return Err(PARAM);
        }
        Ok(control)
    }
}

/// The pair that hands a call the guard's context.
fn context(guard: &Guard) -> (CFTypeRef, CFTypeRef) {
    // SAFETY: the framework's constant is an immutable static; the context is a live object
    // that the dictionary retains.
    unsafe { (kSecUseAuthenticationContext, guard.unlock.context()) }
}

/// The real Keychain.
#[derive(Clone, Copy, Debug, Default)]
pub struct Security;

/// An extension reads and writes the containing app's group, including newly added slots.
struct Scope<'a>(Option<&'a str>);

impl Scope<'_> {
    fn query(&self, item: Item, extra: &[(CFTypeRef, CFTypeRef)]) -> Owned {
        let Some(group) = self.0 else {
            return Security::query(item, extra);
        };
        let group = string(group);
        // SAFETY: the framework's key is immutable. The query retains the group.
        let mut pairs = vec![(unsafe { kSecAttrAccessGroup }, group.0)];
        pairs.extend_from_slice(extra);
        Security::query(item, &pairs)
    }
}

impl Security {
    pub fn in_group(group: &str) -> impl SecOps + '_ {
        Scope(Some(group))
    }

    fn attributes(item: Item) -> Result<Owned, i32> {
        // SAFETY: the framework's constants are immutable statics.
        Self::matching(Self::query(item, unsafe {
            &[
                (kSecReturnAttributes, kCFBooleanTrue),
                (kSecUseAuthenticationUI, kSecUseAuthenticationUIFail),
            ]
        }))
    }

    fn matching(query: Owned) -> Result<Owned, i32> {
        let mut found: CFTypeRef = null();
        // SAFETY: `query` is a live dictionary; a success returns one owned object.
        status(unsafe { SecItemCopyMatching(query.0, &mut found) })?;
        Ok(Owned(found))
    }

    fn copy_data(query: Owned) -> Result<Vec<u8>, i32> {
        let found = Self::matching(query)?;
        // SAFETY: `found` is the data object the query returned.
        Ok(unsafe {
            let len = CFDataGetLength(found.0) as usize;
            if len == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(CFDataGetBytePtr(found.0), len).to_vec()
            }
        })
    }

    /// The item's query, `extra` appended.
    fn query(item: Item, extra: &[(CFTypeRef, CFTypeRef)]) -> Owned {
        let (service, account) = (string(item.service), string(item.account));
        // SAFETY: the framework's constants are immutable statics.
        let mut pairs = unsafe {
            vec![
                (kSecClass, kSecClassGenericPassword),
                (kSecAttrService, service.0),
                (kSecAttrAccount, account.0),
                (kSecUseDataProtectionKeychain, kCFBooleanTrue),
            ]
        };
        pairs.extend_from_slice(extra);
        dictionary(&pairs)
    }
}

impl SecOps for Scope<'_> {
    fn copy(&self, item: Item) -> Result<Vec<u8>, i32> {
        // SAFETY: the framework's constants are immutable statics.
        let query = self.query(item, unsafe {
            &[
                (kSecReturnData, kCFBooleanTrue),
                (kSecUseAuthenticationUI, kSecUseAuthenticationUIFail),
            ]
        });
        Security::copy_data(query)
    }

    fn add(&self, item: Item, bytes: &[u8]) -> Result<(), i32> {
        let value = data(bytes);
        // SAFETY: the framework's constants are immutable statics.
        let attributes = self.query(item, unsafe {
            &[
                (kSecValueData, value.0),
                (
                    kSecAttrAccessible,
                    kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
                ),
            ]
        });
        // SAFETY: `attributes` is a live dictionary and no result is asked for.
        status(unsafe { SecItemAdd(attributes.0, std::ptr::null_mut()) })
    }

    fn update(&self, item: Item, bytes: &[u8]) -> Result<(), i32> {
        // SAFETY: `update_with` hands over two live dictionaries.
        update_with(self, item, bytes, |query, change| unsafe {
            SecItemUpdate(query, change)
        })
    }

    fn delete(&self, item: Item) -> Result<(), i32> {
        // SAFETY: the framework constants and query are live.
        unsafe {
            let query = self.query(
                item,
                &[(kSecUseAuthenticationUI, kSecUseAuthenticationUIFail)],
            );
            status(SecItemDelete(query.0))
        }
    }
}

impl SecOps for Security {
    fn copy(&self, item: Item) -> Result<Vec<u8>, i32> {
        Scope(None).copy(item)
    }

    fn add(&self, item: Item, bytes: &[u8]) -> Result<(), i32> {
        Scope(None).add(item, bytes)
    }

    fn update(&self, item: Item, bytes: &[u8]) -> Result<(), i32> {
        Scope(None).update(item, bytes)
    }

    fn delete(&self, item: Item) -> Result<(), i32> {
        Scope(None).delete(item)
    }

    fn update_kept(&self, item: Item, bytes: &[u8]) -> Result<(), i32> {
        // SAFETY: `refresh_with` hands over two live dictionaries.
        refresh_with(
            item,
            bytes,
            &Self::attributes(item)?,
            |query, change| unsafe { SecItemUpdate(query, change) },
        )
    }

    fn copy_exact2(&self, item: Item, mark: Item) -> Result<Vec<u8>, i32> {
        let marker = match Self::attributes(mark) {
            // An unconditional write can be the store's first operation.
            Err(crate::ITEM_NOT_FOUND) => {
                crate::unlocked(self, mark)?;
                Self::attributes(mark)?
            }
            result => result?,
        };
        // SAFETY: the framework's constants are immutable statics.
        Self::copy_data(scoped_query(item, &marker, unsafe {
            &[(kSecReturnData, kCFBooleanTrue)]
        })?)
    }

    fn move_service(&self, item: Item, mark: Item, service: &str) -> Result<(), i32> {
        // SAFETY: `move_with` hands over two live dictionaries.
        move_with(
            item,
            &Self::attributes(mark)?,
            service,
            |query, change| unsafe { SecItemUpdate(query, change) },
        )
    }

    fn delete_exact2(&self, item: Item, mark: Item) -> Result<(), i32> {
        let query = scoped_query(item, &Self::attributes(mark)?, &[])?;
        // SAFETY: `query` is a live dictionary.
        status(unsafe { SecItemDelete(query.0) })
    }

    fn copy_guarded(&self, item: Item, guard: &Guard) -> Result<Vec<u8>, i32> {
        // SAFETY: the framework's constants are immutable statics.
        let query = Self::query(item, unsafe {
            &[
                (kSecReturnData, kCFBooleanTrue),
                (kSecMatchLimit, kSecMatchLimitOne),
                context(guard),
            ]
        });
        Self::copy_data(query)
    }

    fn add_guarded(&self, item: Item, guard: &Guard, bytes: &[u8]) -> Result<(), i32> {
        let value = data(bytes);
        let control = Owned(guard.protection.access_control()?);
        // SAFETY: the framework's constants are immutable statics.
        let attributes = Self::query(item, unsafe {
            &[
                (kSecValueData, value.0),
                (kSecAttrAccessControl, control.0),
                context(guard),
            ]
        });
        // SAFETY: `attributes` is a live dictionary and no result is asked for.
        status(unsafe { SecItemAdd(attributes.0, std::ptr::null_mut()) })
    }

    fn update_guarded(&self, item: Item, guard: &Guard, bytes: &[u8]) -> Result<(), i32> {
        let value = data(bytes);
        let query = Self::query(item, &[context(guard)]);
        // SAFETY: the framework's constant is an immutable static.
        let change = dictionary(unsafe { &[(kSecValueData, value.0)] });
        // SAFETY: both dictionaries are live.
        status(unsafe { SecItemUpdate(query.0, change.0) })
    }

    fn delete_guarded(&self, item: Item, guard: &Guard) -> Result<(), i32> {
        let query = Self::query(item, &[context(guard)]);
        // SAFETY: `query` is a live dictionary.
        status(unsafe { SecItemDelete(query.0) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Update = fn(Item, &[u8], &mut dyn FnMut(CFTypeRef, CFTypeRef) -> i32) -> Result<(), i32>;

    /// Whether `update` hands the call attributes that write the value and keep the item on this
    /// device, readable after first unlock, for a query that names the item in the data
    /// protection Keychain.
    fn protects(update: Update) -> bool {
        let item = Item {
            service: "com.exact.notebook/exact.secrets",
            account: "auth.slot.1",
        };
        let mut seen = None;
        let answered = update(item, b"token", &mut |query, change| {
            // SAFETY: the call's dictionaries are live and the keys are the framework's.
            seen = Some(unsafe {
                let value = CFDictionaryGetValue(change, kSecValueData);
                let bytes = std::slice::from_raw_parts(
                    CFDataGetBytePtr(value),
                    CFDataGetLength(value) as usize,
                );
                bytes == b"token"
                    && CFDictionaryGetValue(change, kSecAttrAccessible)
                        == kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
                    && CFDictionaryGetValue(query, kSecUseDataProtectionKeychain) == kCFBooleanTrue
                    && CFDictionaryGetValue(query, kSecValueData).is_null()
            });
            SUCCESS
        });
        answered == Ok(()) && seen == Some(true)
    }

    #[test]
    fn a_new_slot_in_an_extension_names_the_apps_group() {
        let item = Item {
            service: "example/credentials",
            account: "auth.slot.1",
        };
        for group in [None, Some("team.example")] {
            let query = Scope(group).query(item, &[]);
            // SAFETY: the immutable key and the query are live for the lookup.
            let value = unsafe { CFDictionaryGetValue(query.0, kSecAttrAccessGroup) };
            assert_eq!(!value.is_null(), group.is_some());
        }
    }

    #[test]
    fn an_update_keeps_the_item_on_this_device() {
        assert!(protects(|item, bytes, call| update_with(
            &Scope(None),
            item,
            bytes,
            call
        )));
    }

    #[test]
    fn seeded_an_update_of_the_value_alone_is_caught() {
        fn value_alone(
            item: Item,
            bytes: &[u8],
            call: &mut dyn FnMut(CFTypeRef, CFTypeRef) -> i32,
        ) -> Result<(), i32> {
            let (value, query) = (data(bytes), Security::query(item, &[]));
            // SAFETY: the framework's constant is an immutable static.
            let change = dictionary(unsafe { &[(kSecValueData, value.0)] });
            status(call(query.0, change.0))
        }
        assert!(!protects(value_alone));
    }

    #[test]
    fn a_refresh_keeps_device_only_access_controls() {
        let item = Item {
            service: "app/exact.secrets",
            account: "session",
        };
        // SAFETY: the framework constants and the callback dictionaries are live.
        unsafe {
            for class in [
                kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
                kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
                kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly,
            ] {
                let attrs = dictionary(&[
                    (kSecAttrAccessible, class),
                    (kSecAttrAccessGroup, string("group").0),
                ]);
                refresh_with(item, b"new", &attrs, |query, change| {
                    assert_eq!(CFDictionaryGetValue(query, kSecAttrAccessible), class);
                    assert_eq!(CFDictionaryGetCount(change), 1);
                    assert!(!CFDictionaryGetValue(change, kSecValueData).is_null());
                    SUCCESS
                })
                .unwrap();
            }
        }
    }

    #[test]
    fn a_move_changes_only_the_service_in_the_markers_group_without_prompting() {
        let item = Item {
            service: "app",
            account: "session",
        };
        let group = string("app.group");
        let service = "app/exact.secrets";
        // SAFETY: the constants and both callback dictionaries are live.
        unsafe {
            let marker = dictionary(&[(kSecAttrAccessGroup, group.0)]);
            let result = move_with(item, &marker, service, |query, change| {
                assert_eq!(
                    CFDictionaryGetValue(query, kSecUseDataProtectionKeychain),
                    kCFBooleanTrue
                );
                assert_eq!(
                    CFDictionaryGetValue(query, kSecUseAuthenticationUI),
                    kSecUseAuthenticationUIFail
                );
                assert_eq!(CFDictionaryGetValue(query, kSecAttrAccessGroup), group.0);
                assert_eq!(CFDictionaryGetCount(change), 1);
                let destination = CFDictionaryGetValue(change, kSecAttrService);
                assert!(!destination.is_null() && CFEqual(destination, string(service).0) != 0);
                crate::DUPLICATE_ITEM
            });
            assert_eq!(result, Err(crate::DUPLICATE_ITEM));
        }
    }
}
