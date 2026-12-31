use std::sync::Arc;

struct BorrowedView {
    data: *const u8,
    length: usize,
    handle: u64,
    drop_view: unsafe extern "C" fn(u64),
}

// SAFETY: A library's borrowed view is immutable until Exact calls `drop_view(handle)` once
// from any thread, also after `close` (the library's code is never unloaded).
unsafe impl Send for BorrowedView {}
unsafe impl Sync for BorrowedView {}

impl Drop for BorrowedView {
    fn drop(&mut self) {
        // SAFETY: `handle` came from a nonzero work view of the library that provided `drop_view`.
        unsafe { (self.drop_view)(self.handle) };
    }
}

#[derive(Clone)]
enum Backing {
    Owned {
        words: Arc<Vec<u64>>,
        length: usize,
    },
    /// Package bytes, HTTP bodies and chunks, and WebSocket payloads, taken over without a copy.
    Raw(Arc<Vec<u8>>),
    Borrowed(Arc<BorrowedView>),
}

/// Bytes that Exact holds or borrows without a copy, at an 8-byte-aligned address for owned tables.
#[derive(Clone)]
pub struct Table(Backing);

impl Table {
    pub fn new(bytes: &[u8]) -> Self {
        let word_count = bytes.len().div_ceil(8);
        let mut words = vec![0u64; word_count];
        if !bytes.is_empty() {
            // SAFETY: `words` holds `word_count * 8 >= bytes.len()` initialized bytes.
            let dst = unsafe {
                std::slice::from_raw_parts_mut(words.as_mut_ptr().cast::<u8>(), bytes.len())
            };
            dst.copy_from_slice(bytes);
        }
        Self(Backing::Owned {
            words: Arc::new(words),
            length: bytes.len(),
        })
    }

    pub fn from_words(words: Vec<u64>, length: usize) -> Self {
        assert!(length <= words.len().saturating_mul(8));
        Self(Backing::Owned {
            words: Arc::new(words),
            length,
        })
    }

    /// Takes ownership of raw sidecar bytes without copying (not for 8-byte-aligned IBSL slabs).
    pub fn from_vec(bytes: Vec<u8>) -> Self {
        Self(Backing::Raw(Arc::new(bytes)))
    }

    /// Borrows immutable library memory without copying; calls `drop_view(handle)` once when the
    /// last clone drops (from any thread, also after `close`).
    ///
    /// # Safety
    /// When `length > 0`, `data..data + length` must be valid, immutable bytes until
    /// `drop_view(handle)` is called, and `drop_view` must remain callable until process exit.
    pub unsafe fn borrowed(
        data: *const u8,
        length: usize,
        handle: u64,
        drop_view: unsafe extern "C" fn(u64),
    ) -> Self {
        debug_assert_ne!(handle, 0);
        Self(Backing::Borrowed(Arc::new(BorrowedView {
            data,
            length,
            handle,
            drop_view,
        })))
    }

    pub fn bytes(&self) -> &[u8] {
        match &self.0 {
            Backing::Owned { words, length } => {
                if *length == 0 {
                    &[]
                } else {
                    // SAFETY: `words` holds at least `length` initialized bytes.
                    unsafe { std::slice::from_raw_parts(words.as_ptr().cast(), *length) }
                }
            }
            Backing::Raw(bytes) => bytes.as_slice(),
            Backing::Borrowed(view) => {
                if view.length == 0 {
                    &[]
                } else {
                    // SAFETY: guaranteed by `Table::borrowed` until `BorrowedView` drops.
                    unsafe { std::slice::from_raw_parts(view.data, view.length) }
                }
            }
        }
    }

    pub fn len(&self) -> usize {
        match &self.0 {
            Backing::Owned { length, .. } => *length,
            Backing::Raw(bytes) => bytes.len(),
            Backing::Borrowed(view) => view.length,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Returns the library handle when this table is borrowed directly from the library owning
    /// `drop_view`, enabling zero-copy pass-back into that library's direct functions.
    pub fn borrowed_from(&self, drop_view: unsafe extern "C" fn(u64)) -> Option<u64> {
        match &self.0 {
            Backing::Borrowed(view) if view.drop_view as usize == drop_view as usize => {
                Some(view.handle)
            }
            _ => None,
        }
    }
}

impl AsRef<[u8]> for Table {
    fn as_ref(&self) -> &[u8] {
        self.bytes()
    }
}
