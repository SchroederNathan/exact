//! Little-endian readers shared by the canvas records. The enclosing decoder
//! decides whether a following block is allowed and which flags are legal.

pub(crate) struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self { rest: bytes }
    }

    #[cfg(all(exact_native, any(exact_dialogs, exact_native_views, exact_video)))]
    pub(crate) fn block(bytes: &'a [u8], magic: u32) -> Option<Self> {
        let mut reader = Self::new(bytes);
        (reader.word()? == magic).then_some(reader)
    }

    pub(crate) fn remaining(&self) -> usize {
        self.rest.len()
    }

    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        self.rest.split_off(..len)
    }

    pub(crate) fn byte(&mut self) -> Option<u8> {
        self.rest.split_off_first().copied()
    }

    pub(crate) fn word(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    pub(crate) fn float(&mut self) -> Option<f32> {
        self.word().map(f32::from_bits)
    }

    pub(crate) fn text(&mut self) -> Option<String> {
        let len = self.word()? as usize;
        std::str::from_utf8(self.take(len)?).ok().map(str::to_owned)
    }

    /// Bound the count by the remaining bytes before reserving any row storage.
    pub(crate) fn rows<T>(
        &mut self,
        minimum: usize,
        reserve_limit: usize,
        mut read: impl FnMut(&mut Self) -> Option<T>,
    ) -> Option<Vec<T>> {
        let count = self.word()? as usize;
        if count > self.remaining() / minimum {
            return None;
        }
        let mut rows = Vec::with_capacity(count.min(reserve_limit));
        for _ in 0..count {
            rows.push(read(self)?);
        }
        Some(rows)
    }
}
