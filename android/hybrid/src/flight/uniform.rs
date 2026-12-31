//! Gives each revision of the scene to the uniform renderer, whose library is beside this one
//! (LLP 1172.023.007).
use crate::core_engine::CoreEngine;
use crate::jni::{lend, JClass, JLong, JNIEnv, JObject};
use crate::tier2_text::new_faces;
use crate::Session;
use exact_scene::{Array, Revision};
use std::ffi::c_void;

type Rows = unsafe extern "C" fn(*const c_void, u32, *mut usize) -> *const c_void;
type Apply =
    unsafe extern "C" fn(*const c_void, *const c_void, *const c_void, Rows, *const u8, usize);

/// A view of that library, and its function that takes a revision.
pub(crate) struct Uniform {
    view: *const c_void,
    apply: Apply,
    /// How many of the engine's faces the view has.
    faces: usize,
}

impl Uniform {
    pub(crate) fn apply(&mut self, revision: &Revision, engine: &CoreEngine) {
        let faces = new_faces(engine, self.faces).map(|names| {
            self.faces = names.len();
            let lines = names.iter().map(|(_, name)| format!("{name}\n"));
            lines.collect::<String>()
        });
        let (names, count) = faces
            .as_ref()
            .map_or((std::ptr::null(), 0), |f| (f.as_ptr(), f.len()));
        let header = (&raw const revision.header).cast();
        let revision = (&raw const *revision).cast();
        // SAFETY: The host closes the view after the session, and `rows` reads the revision.
        unsafe { (self.apply)(self.view, header, revision, rows, names, count) }
    }
}

unsafe extern "C" fn rows(revision: *const c_void, array: u32, count: *mut usize) -> *const c_void {
    // SAFETY: Only `apply` gives this function out, with a revision that lives as long as the call.
    let revision = unsafe { &*revision.cast::<Revision>() };
    let (rows, n) = Array::of(array).map_or((std::ptr::null(), 0), |a| revision.array(a));
    unsafe { *count = n };
    rows.cast()
}

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_UniformScenes_join(
    _: JNIEnv,
    _: JClass,
    session: JLong,
    view: JLong,
    apply: JLong,
) {
    let Some(session) = (session as *mut Session).as_mut() else {
        return;
    };
    session.tier2_delta.uniform = Some(Uniform {
        view: view as *const c_void,
        // SAFETY: `apply` is the address that the renderer's library gives of such a function.
        apply: unsafe { std::mem::transmute::<*const c_void, Apply>(apply as *const c_void) },
        faces: 0,
    });
}

/// The bundled file of a face, for text that Android draws itself.
#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_UniformScenes_file(
    env: JNIEnv,
    _: JClass,
    face: i32,
) -> JObject {
    lend(env, exact_uniform_text::Face::of(face as u32).bytes())
}

#[no_mangle]
pub extern "C" fn exact_uniform_font(file: usize) -> exact_uniform_text::FontBytes {
    exact_uniform_text::bundled_bytes(file).into()
}

/// Gives `out` the text that the host draws a symbol from, if there is a symbol of that name.
///
/// # Safety
/// `name` has `length` bytes, and `give` takes `out`.
#[cfg(exact_canvas_images)]
#[no_mangle]
pub unsafe extern "C" fn exact_uniform_symbol(
    name: *const u8,
    length: usize,
    out: *mut c_void,
    give: unsafe extern "C" fn(*mut c_void, *const u8, usize),
) {
    let name = std::str::from_utf8(std::slice::from_raw_parts(name, length));
    if let Some(text) = name.ok().and_then(crate::symbols::encode_symbol) {
        give(out, text.as_ptr(), text.len());
    }
}

/// The colour of a role in the host's drawing, as 0xRRGGBBAA, or 0 where it has none. `accent` is the
/// nearest `accent-color` around what has the role, or null.
///
/// # Safety
/// `palette` has the words of a palette, and `accent` one colour as 0xRRGGBBAA.
#[cfg(exact_dynamic_colours)]
#[no_mangle]
pub unsafe extern "C" fn exact_uniform_colour(
    palette: *const [i32; crate::dynamic_colours::DYNAMIC_PALETTE_WORDS],
    role: u32,
    dark: bool,
    accent: *const u32,
) -> u32 {
    let (palette, accent) = (palette.as_ref(), accent.as_ref());
    let palette = palette.map(|words| &words[..]).unwrap_or_default();
    crate::dynamic_colours::apart(palette, role, dark, accent.copied()).unwrap_or_default()
}
