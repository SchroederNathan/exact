use crate::{
    abi, json, runtime,
    slab::{Row, Rows, RowsIter, ERR_TABLE},
    Error,
};
use core::marker::PhantomData;
use exact_slab::{
    align8, write_header, zero_tail, Header, SlabBuilder, WordsRowSink, FLAG_ASCII_ONLY,
    MAX_IBSL_BYTES, SLAB_DIR_ENTRY_BYTES, SLAB_HEADER_BYTES, WASM_MAX_BYTES,
};
#[cfg(not(target_arch = "wasm32"))]
use std::ops::Deref;
#[cfg(target_arch = "wasm32")]
use std::sync::OnceLock;
use std::{
    borrow::Borrow,
    fmt,
    future::Future,
    ops::{Bound, RangeBounds},
    sync::Arc,
};

const fn max_table_bytes() -> usize {
    #[cfg(target_arch = "wasm32")]
    {
        WASM_MAX_BYTES
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = WASM_MAX_BYTES;
        MAX_IBSL_BYTES
    }
}

#[derive(Clone)]
enum SlabStorage {
    Words(Vec<u64>),
    Raw(Vec<u8>),
}

/// Owned, 8-byte-aligned IBSL v1 byte image (or raw byte buffer) built by Rust on any thread.
#[doc(hidden)]
#[derive(Clone)]
pub struct SlabBuf {
    storage: SlabStorage,
    length: usize,
    row_count: usize,
    rows_offset: usize,
    pool_offset: usize,
    pool_len: usize,
    ascii_only: bool,
}

impl SlabBuf {
    fn from_words(words: Vec<u64>, length: usize, header: Header) -> Self {
        Self {
            storage: SlabStorage::Words(words),
            length,
            row_count: header.row_count,
            rows_offset: header.rows_offset,
            pool_offset: header.pool_offset,
            pool_len: header.pool_end - header.pool_offset,
            ascii_only: header.flags & FLAG_ASCII_ONLY != 0,
        }
    }

    pub(crate) fn from_raw_bytes(bytes: Vec<u8>) -> Self {
        let length = bytes.len();
        Self {
            storage: SlabStorage::Raw(bytes),
            length,
            row_count: 0,
            rows_offset: 0,
            pool_offset: 0,
            pool_len: 0,
            ascii_only: false,
        }
    }

    fn from_validated_slice(bytes: &[u8], header: Header) -> Self {
        let mut words = vec![0u64; bytes.len().div_ceil(8)];
        if !bytes.is_empty() {
            // SAFETY: `words` holds at least `bytes.len()` initialized bytes.
            let dst = unsafe {
                core::slice::from_raw_parts_mut(words.as_mut_ptr().cast::<u8>(), bytes.len())
            };
            dst.copy_from_slice(bytes);
        }
        Self::from_words(words, bytes.len(), header)
    }

    #[inline]
    pub(crate) fn bytes(&self) -> &[u8] {
        match &self.storage {
            // SAFETY: `words` holds at least `self.length` initialized bytes.
            SlabStorage::Words(words) => unsafe {
                core::slice::from_raw_parts(words.as_ptr().cast::<u8>(), self.length)
            },
            SlabStorage::Raw(bytes) => bytes.as_slice(),
        }
    }

    #[inline]
    fn words_mut(&mut self) -> &mut Vec<u64> {
        match &mut self.storage {
            SlabStorage::Words(words) => words,
            SlabStorage::Raw(_) => unreachable!("IBSL table editor only opens Words storage"),
        }
    }

    #[inline]
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) fn len(&self) -> usize {
        self.length
    }

    #[inline]
    fn rows_slice(&self) -> &[u8] {
        &self.bytes()[self.rows_offset..self.pool_offset]
    }

    #[inline]
    fn pool_slice(&self) -> &[u8] {
        &self.bytes()[self.pool_offset..self.pool_offset + self.pool_len]
    }
}

/// Transfers ownership of one `Arc<SlabBuf>` reference into an ABI `View` with a nonzero handle.
/// The host must later call [`drop_view`] once with `view.handle` from any thread.
pub(crate) fn into_raw_view(buf: Arc<SlabBuf>) -> abi::View {
    let slice = buf.bytes();
    let data = slice.as_ptr();
    let length = slice.len();
    let handle = Arc::into_raw(buf) as usize as u64;
    abi::View {
        handle,
        bytes: abi::Bytes { data, length },
    }
}

/// Releases one `Arc<SlabBuf>` reference previously handed to Exact through [`into_raw_view`].
///
/// # Safety
/// `handle` must be 0 or come from [`into_raw_view`] and be passed here at most once.
pub(crate) unsafe extern "C" fn drop_view(handle: u64) {
    if handle != 0 {
        let ptr = handle as usize as *const SlabBuf;
        // SAFETY: `handle` came from `Arc::into_raw(buf)` in `into_raw_view`.
        drop(unsafe { Arc::from_raw(ptr) });
    }
}

/// Keeps an Exact-owned table handle alive across awaits and threads until the last `Table<T>`
/// clone drops.
#[doc(hidden)]
pub struct ExactHold {
    handle: u64,
    header: Header,
    #[cfg(not(target_arch = "wasm32"))]
    bytes: abi::Bytes,
    #[cfg(target_arch = "wasm32")]
    length: usize,
    #[cfg(target_arch = "wasm32")]
    cached: OnceLock<Vec<u64>>,
    _hold: runtime::Hold,
}

// SAFETY: Exact's table memory is immutable until `_hold` releases `handle`, and `close` waits
// until every `Hold` drops before Exact frees the table.
unsafe impl Send for ExactHold {}
unsafe impl Sync for ExactHold {}

impl ExactHold {
    #[inline]
    fn bytes(&self) -> &[u8] {
        #[cfg(not(target_arch = "wasm32"))]
        {
            // SAFETY: Exact holds this memory immutable until `_hold` drops.
            unsafe { bytes(&self.bytes) }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let words = self.cached.get_or_init(|| {
                let mut words = vec![0u64; self.length.div_ceil(8)];
                if self.length > 0 {
                    // SAFETY: `words` holds at least `self.length` writable 8-byte-aligned bytes.
                    let status = unsafe {
                        abi::wasm::read(self.handle, 0, self.length, words.as_mut_ptr().cast())
                    };
                    assert_eq!(
                        status, 0,
                        "Exact refused to read table handle {}",
                        self.handle
                    );
                }
                words
            });
            // SAFETY: `words` holds at least `self.length` initialized bytes.
            unsafe { core::slice::from_raw_parts(words.as_ptr().cast::<u8>(), self.length) }
        }
    }

    #[inline]
    pub(crate) fn handle(&self) -> u64 {
        self.handle
    }

    #[inline]
    fn byte_len(&self) -> usize {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.bytes.length
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.length
        }
    }
}

/// Internal backing of a `Table<T>` returned as a source answer.
#[doc(hidden)]
pub enum AnswerTable {
    /// Rust-owned table handed over without a copy via `EXACT_ANSWER_VIEW` + `drop_view`
    /// (copied once on wasm32 with handle 0).
    Owned(Arc<SlabBuf>),
    /// Exact-owned table passed through without a copy via `EXACT_ANSWER_HANDLE`.
    Exact(Arc<ExactHold>),
}

impl AnswerTable {
    /// Wraps raw bytes as an owned table handed over via `EXACT_ANSWER_VIEW` + `drop_view`.
    pub fn from_raw_bytes(bytes: &[u8]) -> Self {
        let mut words = vec![0u64; bytes.len().div_ceil(8)];
        if !bytes.is_empty() {
            // SAFETY: `words` holds at least `bytes.len()` initialized bytes.
            let dst = unsafe {
                core::slice::from_raw_parts_mut(words.as_mut_ptr().cast::<u8>(), bytes.len())
            };
            dst.copy_from_slice(bytes);
        }
        Self::Owned(Arc::new(SlabBuf {
            storage: SlabStorage::Words(words),
            length: bytes.len(),
            row_count: 0,
            rows_offset: 0,
            pool_offset: 0,
            pool_len: 0,
            ascii_only: false,
        }))
    }

    /// Wraps an incoming `RawTable` for zero-copy passthrough via `EXACT_ANSWER_HANDLE`, keeping
    /// it automatically if held past the current turn.
    pub fn from_raw_table(table: RawTable) -> Self {
        let hold = runtime::current(|rt| rt.acquire_table(table.handle));
        let dummy = Header {
            row_count: 0,
            rows_offset: 0,
            pool_offset: 0,
            pool_end: 0,
            flags: 0,
        };
        #[cfg(not(target_arch = "wasm32"))]
        let exact = ExactHold {
            handle: table.handle,
            header: dummy,
            bytes: table.bytes,
            _hold: hold,
        };
        #[cfg(target_arch = "wasm32")]
        let exact = ExactHold {
            handle: table.handle,
            header: dummy,
            length: table.bytes.length,
            cached: OnceLock::new(),
            _hold: hold,
        };
        Self::Exact(Arc::new(exact))
    }
}

enum Backing {
    Owned(Arc<SlabBuf>),
    Exact(Arc<ExactHold>),
}

impl Clone for Backing {
    fn clone(&self) -> Self {
        match self {
            Self::Owned(buf) => Self::Owned(Arc::clone(buf)),
            Self::Exact(hold) => Self::Exact(Arc::clone(hold)),
        }
    }
}

/// An immutable, reference-counted IBSL v1 table of flat Contract `T` records (LLP 1279 D4).
///
/// `Table<T>` is `Send + Sync + Clone`: cloning counts a reference without copying rows. It can
/// be built, read, and edited (`table.edit()`) on any thread, returned from sources and direct
/// functions without copying on native hosts, and passed through unchanged at zero copy cost.
pub struct Table<T: Row> {
    backing: Backing,
    _marker: PhantomData<fn() -> T>,
}

impl<T: Row> Clone for Table<T> {
    fn clone(&self) -> Self {
        Self {
            backing: self.backing.clone(),
            _marker: PhantomData,
        }
    }
}

// SAFETY: `Backing` holds only `Arc<SlabBuf>` or `Arc<ExactHold>`, both `Send + Sync`, and
// `PhantomData<fn() -> T>` holds no `T`.
unsafe impl<T: Row> Send for Table<T> {}
unsafe impl<T: Row> Sync for Table<T> {}

impl<T: Row> Default for Table<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Row> Table<T> {
    /// Creates an empty table with zero rows.
    pub fn new() -> Self {
        let mut words = vec![0u64; SLAB_HEADER_BYTES >> 3];
        write_header(
            &mut words,
            T::SCHEMA_ID,
            0,
            T::ROW_STRIDE as u32,
            T::HAS_NULL_MASK,
            true,
            SLAB_HEADER_BYTES as u32,
            SLAB_HEADER_BYTES as u32,
            0,
            SLAB_HEADER_BYTES as u64,
        );
        let header = Header {
            row_count: 0,
            rows_offset: SLAB_HEADER_BYTES,
            pool_offset: SLAB_HEADER_BYTES,
            pool_end: SLAB_HEADER_BYTES,
            flags: FLAG_ASCII_ONLY
                | if T::HAS_NULL_MASK {
                    exact_slab::FLAG_HAS_NULL_MASK
                } else {
                    0
                },
        };
        Self::from_buf(SlabBuf::from_words(words, SLAB_HEADER_BYTES, header))
    }

    fn from_buf(buf: SlabBuf) -> Self {
        Self {
            backing: Backing::Owned(Arc::new(buf)),
            _marker: PhantomData,
        }
    }

    /// Starts an empty builder for pushing rows of type `T`.
    pub fn builder() -> TableBuilder<T> {
        TableBuilder::new()
    }

    /// Starts a builder pre-sized for `rows` rows.
    pub fn with_capacity(rows: usize) -> TableBuilder<T> {
        TableBuilder::with_capacity(rows)
    }

    /// Builds a table from a slice in one allocation by summing string lengths up front.
    pub fn try_from_slice(rows: &[T]) -> Result<Self, Error> {
        let row_count = rows.len();
        if row_count == 0 {
            return Ok(Self::new());
        }
        let max_bytes = max_table_bytes();
        let limit_err = || {
            let msg = if max_bytes < MAX_IBSL_BYTES {
                "WebAssembly memory limit: table exceeds 16 MiB"
            } else {
                "table exceeds 4 GiB IBSL v1 format limit"
            };
            Error::code("E_TABLE", msg)
        };
        if u32::try_from(row_count).is_err() {
            return Err(limit_err());
        }
        let mut pool_cap = 0usize;
        for row in rows {
            pool_cap = pool_cap
                .checked_add(row.str_bytes())
                .ok_or_else(limit_err)?;
        }
        if u32::try_from(pool_cap).is_err() {
            return Err(limit_err());
        }
        let rows_off = row_count
            .checked_mul(SLAB_DIR_ENTRY_BYTES)
            .and_then(|n| SLAB_HEADER_BYTES.checked_add(n))
            .map(align8)
            .ok_or_else(limit_err)?;
        let pool_off = row_count
            .checked_mul(T::ROW_STRIDE)
            .and_then(|n| rows_off.checked_add(n))
            .map(align8)
            .ok_or_else(limit_err)?;
        let total = pool_off
            .checked_add(pool_cap)
            .and_then(|n| n.checked_add(7).map(|x| x & !7))
            .ok_or_else(limit_err)?;
        if total > max_bytes || u32::try_from(rows_off).is_err() || u32::try_from(pool_off).is_err()
        {
            return Err(limit_err());
        }

        let mut words = vec![0u64; total >> 3];
        for r in 0..row_count {
            words[(SLAB_HEADER_BYTES + r * SLAB_DIR_ENTRY_BYTES + 8) >> 3] = 1;
        }
        let mut pool_len = 0usize;
        let mut ascii_only = true;
        for (r, row) in rows.iter().enumerate() {
            let row_off = rows_off + r * T::ROW_STRIDE;
            let mut sink = WordsRowSink::new(
                &mut words,
                row_off,
                pool_off,
                &mut pool_len,
                max_bytes,
                &mut ascii_only,
            );
            row.write_row(&mut sink)
                .map_err(|why| Error::code("E_TABLE", why))?;
        }
        let final_total = align8(pool_off + pool_len);
        write_header(
            &mut words,
            T::SCHEMA_ID,
            row_count as u32,
            T::ROW_STRIDE as u32,
            T::HAS_NULL_MASK,
            ascii_only,
            rows_off as u32,
            pool_off as u32,
            pool_len as u32,
            final_total as u64,
        );
        let header = Header {
            row_count,
            rows_offset: rows_off,
            pool_offset: pool_off,
            pool_end: pool_off + pool_len,
            flags: if ascii_only { FLAG_ASCII_ONLY } else { 0 }
                | if T::HAS_NULL_MASK {
                    exact_slab::FLAG_HAS_NULL_MASK
                } else {
                    0
                },
        };
        Ok(Self::from_buf(SlabBuf::from_words(
            words,
            final_total,
            header,
        )))
    }

    /// Builds a table from a `Vec<T>` in one allocation.
    pub fn try_from_vec(rows: Vec<T>) -> Result<Self, Error> {
        Self::try_from_slice(&rows)
    }

    /// Builds a table from any iterator of `T` rows.
    pub fn try_from_iter<I>(iter: I) -> Result<Self, Error>
    where
        I: IntoIterator,
        I::Item: Borrow<T>,
    {
        let iter = iter.into_iter();
        let (lower, _) = iter.size_hint();
        let mut builder = TableBuilder::with_capacity(lower);
        for row in iter {
            builder.push(row)?;
        }
        Ok(builder.finish())
    }

    /// Opens a table received from Exact in a turn batch, keeping its handle automatically while
    /// any clone of this `Table<T>` lives.
    #[doc(hidden)]
    pub fn from_raw(raw: RawTable) -> Result<Self, Error> {
        let total = raw.len();
        let prefix = total.min(SLAB_HEADER_BYTES);
        let header = raw.read_range(0..prefix, |head| {
            Header::open_header(head, total, T::SCHEMA_ID, T::ROW_STRIDE, T::HAS_NULL_MASK)
        });
        let header = header.map_err(|why| Error::code("E_TABLE", why))?;
        let hold = runtime::current(|rt| rt.acquire_table(raw.handle));
        let exact = ExactHold {
            handle: raw.handle,
            header,
            #[cfg(not(target_arch = "wasm32"))]
            bytes: raw.bytes,
            #[cfg(target_arch = "wasm32")]
            length: total,
            #[cfg(target_arch = "wasm32")]
            cached: OnceLock::new(),
            _hold: hold,
        };
        Ok(Self {
            backing: Backing::Exact(Arc::new(exact)),
            _marker: PhantomData,
        })
    }

    /// Opens an owned `Table<T>` parameter inside a direct function.
    ///
    /// When the host passes back a table created by this library (`view.handle != 0`), clones its
    /// reference count in O(1) without copying. When the table came from JavaScript
    /// (`view.handle == 0`), validates the header and copies once into owned memory.
    ///
    /// # Safety
    /// `view.bytes` must reference readable immutable IBSL v1 bytes for this call, and any
    /// nonzero `view.handle` must have come from this library's [`into_raw_view`] and still be
    /// held alive by the caller.
    #[doc(hidden)]
    pub unsafe fn from_direct(view: &abi::View) -> Result<Self, i32> {
        if view.bytes.length < SLAB_HEADER_BYTES || view.bytes.data.is_null() {
            return Err(ERR_TABLE);
        }
        let slice = unsafe { core::slice::from_raw_parts(view.bytes.data, view.bytes.length) };
        let header = Header::open(slice, T::SCHEMA_ID, T::ROW_STRIDE, T::HAS_NULL_MASK)
            .map_err(|_| ERR_TABLE)?;
        if view.handle != 0 {
            let ptr = view.handle as usize as *const SlabBuf;
            // SAFETY: caller guarantees `view.handle` is a live `Arc<SlabBuf>` from this library.
            unsafe { Arc::increment_strong_count(ptr) };
            let buf = unsafe { Arc::from_raw(ptr) };
            if buf.length != view.bytes.length || buf.bytes().as_ptr() != view.bytes.data {
                return Err(ERR_TABLE);
            }
            return Ok(Self {
                backing: Backing::Owned(buf),
                _marker: PhantomData,
            });
        }
        Ok(Self::from_buf(SlabBuf::from_validated_slice(slice, header)))
    }

    /// Converts this table into an `abi::View` returned from a direct function.
    /// Exact calls `drop_view(view.handle)` once when the JavaScript handle is collected.
    #[doc(hidden)]
    pub fn into_direct_view(self) -> abi::View {
        match self.backing {
            Backing::Owned(buf) => into_raw_view(buf),
            Backing::Exact(hold) => {
                let buf = SlabBuf::from_validated_slice(hold.bytes(), hold.header);
                into_raw_view(Arc::new(buf))
            }
        }
    }

    /// Converts this table into a source answer for `EXACT_ANSWER_VIEW` or `EXACT_ANSWER_HANDLE`.
    #[doc(hidden)]
    pub fn into_answer(self) -> AnswerTable {
        match self.backing {
            Backing::Owned(buf) => AnswerTable::Owned(buf),
            Backing::Exact(hold) => AnswerTable::Exact(hold),
        }
    }

    #[inline]
    fn header(&self) -> Header {
        match &self.backing {
            Backing::Owned(buf) => Header {
                row_count: buf.row_count,
                rows_offset: buf.rows_offset,
                pool_offset: buf.pool_offset,
                pool_end: buf.pool_offset + buf.pool_len,
                flags: if buf.ascii_only { FLAG_ASCII_ONLY } else { 0 }
                    | if T::HAS_NULL_MASK {
                        exact_slab::FLAG_HAS_NULL_MASK
                    } else {
                        0
                    },
            },
            Backing::Exact(hold) => hold.header,
        }
    }

    /// Number of rows in the table.
    #[inline]
    pub fn len(&self) -> usize {
        self.header().row_count
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Total IBSL v1 byte length of this table.
    #[inline]
    pub fn byte_len(&self) -> usize {
        match &self.backing {
            Backing::Owned(buf) => buf.length,
            Backing::Exact(hold) => hold.byte_len(),
        }
    }

    /// Raw IBSL v1 bytes of this table (O(1) slice borrow on native hosts).
    #[doc(hidden)]
    pub fn as_bytes(&self) -> &[u8] {
        match &self.backing {
            Backing::Owned(buf) => buf.bytes(),
            Backing::Exact(hold) => hold.bytes(),
        }
    }

    /// Borrows typed `Rows<'_, T>` directly without copying.
    #[inline]
    pub fn as_rows(&self) -> Rows<'_, T> {
        let h = self.header();
        let bytes = self.as_bytes();
        // SAFETY: `Table<T>` validated header framing and UTF-8 invariants on construction.
        unsafe {
            Rows::from_parts(
                &bytes[h.rows_offset..h.pool_offset],
                &bytes[h.pool_offset..h.pool_end],
                h.row_count,
            )
        }
    }

    /// Lends typed `Rows<'_, T>` to `read` without copying.
    #[inline]
    pub fn rows<R>(&self, read: impl FnOnce(Rows<'_, T>) -> R) -> R {
        read(self.as_rows())
    }

    /// Returns a borrowed view of row `index`, or `None` if out of bounds.
    #[inline]
    pub fn get(&self, index: usize) -> Option<T::Ref<'_>> {
        self.as_rows().get(index)
    }

    /// Iterates borrowed views of every row without copying.
    #[inline]
    pub fn iter(&self) -> RowsIter<'_, T> {
        self.as_rows().iter()
    }

    /// Copies every row into an owned `Vec<T>`.
    pub fn to_vec(&self) -> Vec<T> {
        self.iter().map(T::to_owned).collect()
    }

    /// Opens this table for editing.
    ///
    /// When `self` is an owned table holding the sole reference, no rows are copied; in-place
    /// updates (`set`, `update`) modify the buffer directly. When shared or backed by Exact,
    /// copies once into a unique mutable buffer.
    pub fn edit(self) -> TableEditor<T> {
        let buf = match self.backing {
            Backing::Owned(arc) => match Arc::try_unwrap(arc) {
                Ok(buf) => buf,
                Err(shared) => (*shared).clone(),
            },
            Backing::Exact(hold) => SlabBuf::from_validated_slice(hold.bytes(), hold.header),
        };
        TableEditor {
            state: EditorState::InPlace(buf),
            _marker: PhantomData,
        }
    }

    /// Pointer address of the backing buffer (for zero-copy verification in tests).
    #[doc(hidden)]
    pub fn data_ptr(&self) -> *const u8 {
        self.as_bytes().as_ptr()
    }
}

impl<T: Row> From<Vec<T>> for Table<T> {
    fn from(rows: Vec<T>) -> Self {
        Self::try_from_vec(rows).expect("valid Table<T> from Vec<T>")
    }
}

impl<T: Row> FromIterator<T> for Table<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        Self::try_from_iter(iter).expect("valid Table<T> from iterator")
    }
}

impl<T: Row + PartialEq> PartialEq for Table<T> {
    fn eq(&self, other: &Self) -> bool {
        if self.len() != other.len() {
            return false;
        }
        if core::ptr::eq(self.as_bytes().as_ptr(), other.as_bytes().as_ptr())
            && self.byte_len() == other.byte_len()
        {
            return true;
        }
        self.iter()
            .zip(other.iter())
            .all(|(a, b)| T::to_owned(a) == T::to_owned(b))
    }
}

impl<T: Row + fmt::Debug> fmt::Debug for Table<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.iter().map(T::to_owned))
            .finish()
    }
}

impl<T: Row + json::Encode> json::Encode for Table<T> {
    fn encode(&self, out: &mut json::Writer) -> Result<(), json::Error> {
        out.push_byte(b'[');
        for (i, row) in self.iter().enumerate() {
            if i != 0 {
                out.push_byte(b',');
            }
            T::to_owned(row).encode(out)?;
        }
        out.push_byte(b']');
        Ok(())
    }
}

impl<T: Row + json::Decode> json::Decode for Table<T> {
    fn decode(reader: &mut json::Reader<'_>, path: &mut json::Path) -> Result<Self, json::Error> {
        let mut builder = TableBuilder::<T>::new();
        reader.array(path, |_, r, p| {
            let item = T::decode(r, p)?;
            builder.push(&item).map_err(|err| p.error(err.message))?;
            Ok(())
        })?;
        Ok(builder.finish())
    }
}

/// Builds a [`Table<T>`] by pushing rows on any thread.
pub struct TableBuilder<T: Row> {
    inner: SlabBuilder,
    _marker: PhantomData<fn() -> T>,
}

// SAFETY: `SlabBuilder` owns plain `Vec<u8>` buffers; `PhantomData<fn() -> T>` holds no `T`.
unsafe impl<T: Row> Send for TableBuilder<T> {}
unsafe impl<T: Row> Sync for TableBuilder<T> {}

impl<T: Row> Default for TableBuilder<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Row> TableBuilder<T> {
    pub fn new() -> Self {
        Self {
            inner: SlabBuilder::new(
                T::SCHEMA_ID,
                T::ROW_STRIDE,
                T::HAS_NULL_MASK,
                max_table_bytes(),
            ),
            _marker: PhantomData,
        }
    }

    pub fn with_capacity(rows: usize) -> Self {
        Self::with_byte_capacity(rows, 0)
    }

    pub fn with_byte_capacity(rows: usize, string_bytes: usize) -> Self {
        Self {
            inner: SlabBuilder::with_capacity(
                T::SCHEMA_ID,
                T::ROW_STRIDE,
                T::HAS_NULL_MASK,
                rows,
                string_bytes,
                max_table_bytes(),
            ),
            _marker: PhantomData,
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.inner.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    /// Appends one row to the table.
    pub fn push(&mut self, row: impl Borrow<T>) -> Result<&mut Self, Error> {
        let row = row.borrow();
        self.inner
            .push_with(|sink| row.write_row(sink))
            .map_err(|why| Error::code("E_TABLE", why))?;
        Ok(self)
    }

    /// Appends every row from `iter`.
    pub fn extend<I>(&mut self, iter: I) -> Result<&mut Self, Error>
    where
        I: IntoIterator,
        I::Item: Borrow<T>,
    {
        for row in iter {
            self.push(row)?;
        }
        Ok(self)
    }

    /// Seals the accumulated rows into an immutable [`Table<T>`].
    pub fn finish(self) -> Table<T> {
        let (words, total) = self.inner.finish_words();
        // SAFETY: `SlabBuilder::finish_words` writes a valid IBSL v1 header matching `T`.
        let header = Header::open(
            unsafe { core::slice::from_raw_parts(words.as_ptr().cast::<u8>(), total) },
            T::SCHEMA_ID,
            T::ROW_STRIDE,
            T::HAS_NULL_MASK,
        )
        .expect("builder produced valid IBSL header");
        Table::from_buf(SlabBuf::from_words(words, total, header))
    }
}

enum EditorState {
    InPlace(SlabBuf),
    Builder(SlabBuilder),
}

/// Mutable editor obtained from [`Table::edit`].
///
/// Row updates (`set`, `update`) modify an uniquely owned table buffer in place with zero copies
/// of other rows. Length-changing edits (`push`, `pop`, `truncate`) unpack into a builder lazily.
pub struct TableEditor<T: Row> {
    state: EditorState,
    _marker: PhantomData<fn() -> T>,
}

// SAFETY: `EditorState` holds only owned `Vec` buffers.
unsafe impl<T: Row> Send for TableEditor<T> {}
unsafe impl<T: Row> Sync for TableEditor<T> {}

impl<T: Row> TableEditor<T> {
    #[inline]
    pub fn len(&self) -> usize {
        match &self.state {
            EditorState::InPlace(buf) => buf.row_count,
            EditorState::Builder(b) => b.len(),
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[inline]
    pub fn as_rows(&self) -> Rows<'_, T> {
        match &self.state {
            EditorState::InPlace(buf) => {
                // SAFETY: `buf` holds valid IBSL v1 rows and UTF-8 string pool.
                unsafe { Rows::from_parts(buf.rows_slice(), buf.pool_slice(), buf.row_count) }
            }
            EditorState::Builder(b) => {
                // SAFETY: `b` holds valid IBSL v1 rows and UTF-8 string pool.
                unsafe { Rows::from_parts(b.rows_bytes(), b.pool_bytes(), b.len()) }
            }
        }
    }

    #[inline]
    pub fn get(&self, index: usize) -> Option<T::Ref<'_>> {
        self.as_rows().get(index)
    }

    #[inline]
    pub fn iter(&self) -> RowsIter<'_, T> {
        self.as_rows().iter()
    }

    fn into_builder(&mut self) -> &mut SlabBuilder {
        if let EditorState::InPlace(buf) = &self.state {
            let rows = buf.rows_slice().to_vec();
            let pool = buf.pool_slice().to_vec();
            let builder = SlabBuilder::from_parts(
                T::SCHEMA_ID,
                T::ROW_STRIDE,
                T::HAS_NULL_MASK,
                buf.row_count,
                rows,
                pool,
                buf.ascii_only,
                max_table_bytes(),
            );
            self.state = EditorState::Builder(builder);
        }
        match &mut self.state {
            EditorState::Builder(b) => b,
            EditorState::InPlace(_) => unreachable!(),
        }
    }

    /// Replaces row `index` atomically. When editing a uniquely owned table without prior
    /// length changes, modifies the row in place without copying any other row.
    pub fn set(&mut self, index: usize, row: impl Borrow<T>) -> Result<&mut Self, Error> {
        let row = row.borrow();
        match &mut self.state {
            EditorState::InPlace(buf) => {
                if index >= buf.row_count {
                    return Err(Error::code("E_TABLE", "table row index out of bounds"));
                }
                let row_off = buf.rows_offset + index * T::ROW_STRIDE;
                let word_start = row_off >> 3;
                let word_count = T::ROW_STRIDE >> 3;
                let old_pool_len = buf.pool_len;
                let old_ascii = buf.ascii_only;
                let pool_offset = buf.pool_offset;
                let words = buf.words_mut();
                let backup = words[word_start..word_start + word_count].to_vec();
                let old_words_len = words.len();
                words[word_start..word_start + word_count].fill(0);
                let mut pool_len = old_pool_len;
                let mut ascii_only = old_ascii;
                let res = {
                    let mut sink = WordsRowSink::new(
                        words,
                        row_off,
                        pool_offset,
                        &mut pool_len,
                        max_table_bytes(),
                        &mut ascii_only,
                    )
                    .with_old_row(&backup);
                    row.write_row(&mut sink)
                };
                if let Err(why) = res {
                    words.truncate(old_words_len);
                    words[word_start..word_start + word_count].copy_from_slice(&backup);
                    if old_words_len > 0 {
                        zero_tail(words, pool_offset + old_pool_len, old_words_len * 8);
                    }
                    buf.pool_len = old_pool_len;
                    buf.ascii_only = old_ascii;
                    return Err(Error::code("E_TABLE", why));
                }
                let total = align8(pool_offset + pool_len);
                if words.len() < (total >> 3) {
                    words.resize(total >> 3, 0);
                }
                zero_tail(words, pool_offset + pool_len, total);
                buf.pool_len = pool_len;
                buf.ascii_only = ascii_only;
                buf.length = total;
                Ok(self)
            }
            EditorState::Builder(b) => {
                b.set_with(index, |sink| row.write_row(sink))
                    .map_err(|why| Error::code("E_TABLE", why))?;
                Ok(self)
            }
        }
    }

    /// Reads row `index`, applies `edit`, and writes the modified row back.
    pub fn update(&mut self, index: usize, edit: impl FnOnce(&mut T)) -> Result<&mut Self, Error> {
        let mut row = self
            .get(index)
            .map(T::to_owned)
            .ok_or_else(|| Error::code("E_TABLE", "table row index out of bounds"))?;
        edit(&mut row);
        self.set(index, &row)
    }

    /// Appends a row to the table.
    pub fn push(&mut self, row: impl Borrow<T>) -> Result<&mut Self, Error> {
        let row = row.borrow();
        self.into_builder()
            .push_with(|sink| row.write_row(sink))
            .map_err(|why| Error::code("E_TABLE", why))?;
        Ok(self)
    }

    /// Appends every row from `iter`.
    pub fn extend<I>(&mut self, iter: I) -> Result<&mut Self, Error>
    where
        I: IntoIterator,
        I::Item: Borrow<T>,
    {
        for row in iter {
            self.push(row)?;
        }
        Ok(self)
    }

    /// Removes the last row, returning `true` if the table was non-empty.
    pub fn pop(&mut self) -> bool {
        if self.is_empty() {
            return false;
        }
        self.into_builder().pop()
    }

    /// Truncates the table to at most `new_len` rows.
    pub fn truncate(&mut self, new_len: usize) {
        if new_len < self.len() {
            self.into_builder().truncate(new_len);
        }
    }

    /// Seals the edited table back into an immutable [`Table<T>`].
    pub fn finish(self) -> Table<T> {
        match self.state {
            EditorState::InPlace(mut buf) => {
                let (row_count, ascii_only, rows_offset, pool_offset, pool_len, length) = (
                    buf.row_count as u32,
                    buf.ascii_only,
                    buf.rows_offset as u32,
                    buf.pool_offset as u32,
                    buf.pool_len as u32,
                    buf.length as u64,
                );
                write_header(
                    buf.words_mut(),
                    T::SCHEMA_ID,
                    row_count,
                    T::ROW_STRIDE as u32,
                    T::HAS_NULL_MASK,
                    ascii_only,
                    rows_offset,
                    pool_offset,
                    pool_len,
                    length,
                );
                Table::from_buf(buf)
            }
            EditorState::Builder(b) => {
                let (words, total) = b.finish_words();
                let header = Header::open(
                    unsafe { core::slice::from_raw_parts(words.as_ptr().cast::<u8>(), total) },
                    T::SCHEMA_ID,
                    T::ROW_STRIDE,
                    T::HAS_NULL_MASK,
                )
                .expect("editor builder produced valid IBSL header");
                Table::from_buf(SlabBuf::from_words(words, total, header))
            }
        }
    }
}

/// A raw untyped table view as Exact delivers it in a turn batch.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct RawTable {
    pub(crate) turn: (u64, u64),
    pub(crate) handle: u64,
    pub(crate) bytes: abi::Bytes,
}

impl RawTable {
    pub fn len(&self) -> usize {
        self.bytes.length
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.length == 0
    }

    fn check_turn(&self) {
        let turn = runtime::current(|runtime| runtime.turn());
        assert_eq!(
            self.turn, turn,
            "this table was good for an earlier turn; keep it"
        );
    }

    /// # Panics
    /// After the first `await` that waited, because the address was good for one turn only.
    pub fn read<T>(&self, read: impl FnOnce(&[u8]) -> T) -> T {
        self.read_range(.., read)
    }

    /// Validates this table as typed `R` rows and reads them in place without copying.
    ///
    /// # Panics
    /// As `read` does.
    pub fn rows<R: Row, T>(&self, read: impl FnOnce(Rows<'_, R>) -> T) -> Result<T, Error> {
        self.read(|bytes| {
            // SAFETY: `RawTable` views come only from Exact's IBSL encoder, which validates UTF-8
            // when sealing the table.
            let rows =
                unsafe { Rows::<R>::open(bytes) }.map_err(|why| Error::code("E_TABLE", why))?;
            Ok(read(rows))
        })
    }

    /// Reads `range` of the table: slices in place on native hosts, copies only `range` on wasm32.
    ///
    /// # Panics
    /// As `read` does, or if `range` is outside the table.
    pub fn read_range<T>(
        &self,
        range: impl RangeBounds<usize>,
        read: impl FnOnce(&[u8]) -> T,
    ) -> T {
        self.check_turn();
        let (start, end) = bounds(range, self.bytes.length);
        #[cfg(not(target_arch = "wasm32"))]
        {
            // SAFETY: the address is good until this turn ends, and `read` cannot let it out.
            read(&unsafe { bytes(&self.bytes) }[start..end])
        }
        #[cfg(target_arch = "wasm32")]
        {
            read_imported(self.handle, start, end, read)
        }
    }

    /// Asks Exact at once to hold the table for longer. The answer comes in a later turn.
    ///
    /// # Panics
    /// As `read` does.
    pub fn keep(&self) -> impl Future<Output = Result<RawKept, Error>> {
        self.check_turn();
        let kept = runtime::current(|runtime| runtime.keep(self.handle));
        #[cfg(target_arch = "wasm32")]
        let handle = self.handle;
        let bytes = self.bytes;
        async move {
            let hold = kept.await.map(Arc::new);
            hold.map(|_hold| RawKept {
                #[cfg(target_arch = "wasm32")]
                handle,
                bytes,
                _hold,
            })
            .ok_or_else(|| {
                Error::code(
                    "E_MEMORY",
                    "WebAssembly memory limit: Exact cannot keep another table",
                )
            })
        }
    }
}

/// A raw kept table that any thread can read until dropped.
#[doc(hidden)]
#[derive(Clone)]
pub struct RawKept {
    #[cfg(target_arch = "wasm32")]
    handle: u64,
    bytes: abi::Bytes,
    _hold: Arc<runtime::Hold>,
}

// SAFETY: nobody changes the bytes, and `_hold` keeps them.
unsafe impl Send for RawKept {}
unsafe impl Sync for RawKept {}

impl RawKept {
    pub fn len(&self) -> usize {
        self.bytes.length
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.length == 0
    }

    pub fn read<T>(&self, read: impl FnOnce(&[u8]) -> T) -> T {
        self.read_range(.., read)
    }

    pub fn rows<R: Row, T>(&self, read: impl FnOnce(Rows<'_, R>) -> T) -> Result<T, Error> {
        self.read(|bytes| {
            // SAFETY: `RawKept` views come only from Exact's IBSL encoder.
            let rows =
                unsafe { Rows::<R>::open(bytes) }.map_err(|why| Error::code("E_TABLE", why))?;
            Ok(read(rows))
        })
    }

    pub fn read_range<T>(
        &self,
        range: impl RangeBounds<usize>,
        read: impl FnOnce(&[u8]) -> T,
    ) -> T {
        let (start, end) = bounds(range, self.bytes.length);
        #[cfg(not(target_arch = "wasm32"))]
        {
            // SAFETY: Exact holds the bytes until `_hold` is released.
            read(&unsafe { bytes(&self.bytes) }[start..end])
        }
        #[cfg(target_arch = "wasm32")]
        {
            read_imported(self.handle, start, end, read)
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Deref for RawKept {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        // SAFETY: Exact holds the bytes until `_hold` is released.
        unsafe { bytes(&self.bytes) }
    }
}

fn bounds(range: impl RangeBounds<usize>, length: usize) -> (usize, usize) {
    let start = match range.start_bound() {
        Bound::Included(&n) => n,
        Bound::Excluded(&n) => n.checked_add(1).expect("range start overflow"),
        Bound::Unbounded => 0,
    };
    let end = match range.end_bound() {
        Bound::Included(&n) => n.checked_add(1).expect("range end overflow"),
        Bound::Excluded(&n) => n,
        Bound::Unbounded => length,
    };
    assert!(
        start <= end && end <= length,
        "range {start}..{end} is outside table of {length} bytes"
    );
    (start, end)
}

#[cfg(target_arch = "wasm32")]
fn read_imported<T>(handle: u64, start: usize, end: usize, read: impl FnOnce(&[u8]) -> T) -> T {
    let length = end - start;
    if length == 0 {
        return read(&[]);
    }
    let mut words = vec![0u64; length.div_ceil(8)];
    // SAFETY: `words` holds at least `length` writable, 8-byte-aligned bytes.
    let status = unsafe { abi::wasm::read(handle, start, length, words.as_mut_ptr().cast()) };
    assert_eq!(status, 0, "Exact refused to read table handle {handle}");
    // SAFETY: `words` was initialized to zero and written by `abi::wasm::read` for `length` bytes.
    let bytes = unsafe { core::slice::from_raw_parts(words.as_ptr().cast::<u8>(), length) };
    read(bytes)
}

pub(crate) unsafe fn bytes(bytes: &abi::Bytes) -> &[u8] {
    match bytes.length {
        0 => &[],
        // SAFETY: the caller's.
        length => unsafe { core::slice::from_raw_parts(bytes.data, length) },
    }
}
