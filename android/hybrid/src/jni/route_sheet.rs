use super::*;
use exact_engine_api::{ContentOwnerId, OwnerSample};

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_RouteSheetNative_detents(
    env: JNIEnv,
    _: JClass,
    handle: JLong,
    root: JLong,
) -> JString {
    (handle as *const Session)
        .as_ref()
        .and_then(|s| s.sheet_detents(root as u64))
        .map_or(ptr::null_mut(), |words| new_jstring(env, words))
}

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_RouteSheetNative_resize(
    _: JNIEnv,
    _: JClass,
    handle: JLong,
    root: JLong,
    visit: JLong,
    node: JInt,
    generation: JInt,
    width: JFloat,
    height: JFloat,
    bottom: JFloat,
    keyboard: JFloat,
) {
    let Some(s) = (handle as *mut Session).as_mut() else {
        return;
    };
    let id = ContentOwnerId {
        node: node as u32,
        generation: generation as u32,
    };
    let Some(entry) = s.snapshot.entry(visit as u64).filter(|e| e.node == id.node) else {
        return;
    };
    if width == 0. && height == 0. {
        s.engine_mut().update_owner(id, None);
    } else if entry.modal_group != 0
        && s.snapshot.entry(root as u64).is_some_and(|r| {
            r.modal_group == entry.modal_group
                && r.presentation == exact_scene::Presentation::Sheet as u32
        })
    {
        let sample = OwnerSample {
            width,
            height,
            safe_area: SafeAreaInsets {
                bottom,
                ..Default::default()
            },
            cover: u32::from(s.viewport_cover()),
        };
        s.engine_mut()
            .update_controller(id, sample, Some(keyboard), [0.; 2]);
    }
}
