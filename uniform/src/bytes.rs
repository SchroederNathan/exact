//! Memory for pictures.
use memmap2::MmapMut;
use std::ops::{Deref, DerefMut};

/// From how many bytes on they are in pages of their own.
const OWN: usize = 1 << 18;

/// The bytes of a picture. The system has the memory of a large one back as soon as it is dropped,
/// where an allocator can keep it as the program's own.
pub struct Bytes {
    held: Held,
    /// Whether every pixel is known to be opaque.
    pub(crate) opaque: bool,
}

enum Held {
    Small(Vec<u8>),
    Large(MmapMut),
    Lent(Box<dyn Deref<Target = [u8]> + Send + Sync>),
}

impl Bytes {
    /// So many zeros.
    ///
    /// # Panics
    /// When there is no memory for them, as a vector does.
    pub fn zeros(count: usize) -> Self {
        Self::new(match count < OWN {
            true => Held::Small(vec![0; count]),
            false => Held::Large(MmapMut::map_anon(count).expect("memory for a picture")),
        })
    }

    fn new(held: Held) -> Self {
        Self {
            held,
            opaque: false,
        }
    }

    /// Opaque pixels in memory of the host's, which has it back when they are dropped.
    pub fn lent(pixels: impl Deref<Target = [u8]> + Send + Sync + 'static) -> Self {
        Self {
            held: Held::Lent(Box::new(pixels)),
            opaque: true,
        }
    }
}

impl From<Vec<u8>> for Bytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self::new(Held::Small(bytes))
    }
}

impl FromIterator<u8> for Bytes {
    fn from_iter<I: IntoIterator<Item = u8>>(bytes: I) -> Self {
        Vec::from_iter(bytes).into()
    }
}

impl Deref for Bytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match &self.held {
            Held::Small(bytes) => bytes,
            Held::Large(bytes) => bytes,
            Held::Lent(bytes) => bytes,
        }
    }
}

impl DerefMut for Bytes {
    fn deref_mut(&mut self) -> &mut [u8] {
        self.opaque = false;
        if matches!(self.held, Held::Lent(_)) {
            *self = self.clone();
        }
        match &mut self.held {
            Held::Small(bytes) => bytes,
            Held::Large(bytes) => bytes,
            Held::Lent(_) => unreachable!("it was copied"),
        }
    }
}

impl Clone for Bytes {
    fn clone(&self) -> Self {
        let mut to = Self::zeros(self.len());
        to.copy_from_slice(self);
        to
    }
}

impl PartialEq for Bytes {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl std::fmt::Debug for Bytes {
    fn fmt(&self, to: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(to, "{} bytes", self.len())
    }
}
