//! Core Text behind the text boundaries (LLP 1186 §5.4, §5.7): a `Shaper`
//! for the engine's lines and a `Typesetter` for the platform's. Public
//! Core Text and Core Foundation interface only. Nothing here exists on a
//! platform that is not Apple's.
#![cfg(target_vendor = "apple")]
#![deny(unsafe_code)]
#[allow(unsafe_code)]
pub mod ffi;

mod certify;
mod fonts;
mod shaper;
mod typesetter;
pub use fonts::{BundledFaceSpec, Fonts, StackMember};
pub use shaper::CoreTextShaper;
pub use typesetter::CoreTextTypesetter;

/// Where the platform's dictionary divides a word of a language, in bytes. An empty tag is the
/// device's language.
pub fn hyphens(word: &str, language: &str) -> Vec<usize> {
    let locale = match language {
        "" => ffi::CfLocale::current(),
        tag => ffi::CfLocale::new(&ffi::CfString::of(tag)),
    };
    let Some(locale) = locale else {
        return vec![];
    };
    let utf16 = ffi::Utf16::new(word);
    let places = ffi::divisions(&ffi::CfString::new(&utf16.units), &locale);
    let bytes = |at: &isize| utf16.byte(*at);
    places.iter().rev().map(bytes).collect()
}

pub(crate) type FastBuildHasher =
    std::hash::BuildHasherDefault<exact_layout::no_std_collections::DefaultHasher>;
pub(crate) type FastHashMap<K, V> = std::collections::HashMap<K, V, FastBuildHasher>;
pub(crate) type FastHashSet<K> = std::collections::HashSet<K, FastBuildHasher>;
