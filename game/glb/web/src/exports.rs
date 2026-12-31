//! Plain exports, called by `game/web/convert-worker.mjs` with no bindings
//! generator. Each pointer belongs to one instance, and one into `bytes` is
//! invalid after the next call.

use crate::Converter;

macro_rules! exports {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $out:ty = $body:expr;)*) => {$(
        #[no_mangle]
        #[allow(unsafe_code)]
        pub extern "C" fn $name($($arg: $ty),*) -> $out { $body }
    )*};
}
exports! {
    convert_new() -> *mut Converter = Box::into_raw(Box::default());
    convert_input(c: &mut Converter, len: u32) -> *mut u8 = {
        c.bytes = vec![0; len as usize];
        c.bytes.as_mut_ptr()
    };
    convert_limit(c: &mut Converter) -> u32 = c.limit().into();
    convert_run(c: &mut Converter, hz: u32) -> u32 = c.convert(hz).into();
    convert_output(c: &Converter) -> *const u8 = c.bytes.as_ptr();
    convert_output_len(c: &Converter) -> u32 = c.bytes.len() as u32;
}
