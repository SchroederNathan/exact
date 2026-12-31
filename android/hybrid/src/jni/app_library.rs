//! JNI bridge loading compiled app code (`libexact_app_code.so`) for one Android session
//! (LLP 1279). Passes the real `JavaVM *` and a JNI global reference to the app's `ClassLoader`
//! in `exact_platform`, valid until the process ends, with no process-wide mutable state (P12).

use super::raw::{exception_pending, throw_refusal};
use super::window::owner_wake;
use super::{
    delete_global_ref, env_fn, new_global_ref, try_read_jstring, JBoolean, JClass, JInt, JLong,
    JNIEnv, JObject, JString, JavaVM, FN_GET_JAVA_VM, JNI_OK,
};
use crate::app_library::AppLibraries;
use crate::Session;
use exact_library_session::abi;
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr;

type AppEntry = unsafe extern "C" fn() -> *const AppLibraries;

unsafe fn dlerror_message() -> String {
    let err = libc::dlerror();
    if err.is_null() {
        "unknown dynamic loader error".into()
    } else {
        CStr::from_ptr(err).to_string_lossy().into_owned()
    }
}

session_jni!(Java_exact_android_AppCodeNative_install(
    env, session: &mut Session,
    path: JString,
    class_loader: JObject,
    waker: JObject,
    now_ms: JLong,
) -> JBoolean, fallback(0) {
    if class_loader.is_null() {
        throw_refusal(env, "provide the Android app ClassLoader for app.rs");
        return 0;
    }
    let mut vm: JavaVM = ptr::null();
    let get_vm: extern "C" fn(JNIEnv, *mut JavaVM) -> JInt =
        std::mem::transmute(env_fn(env, FN_GET_JAVA_VM));
    if get_vm(env, &mut vm) != JNI_OK || vm.is_null() {
        throw_refusal(env, "could not read JavaVM for app.rs");
        return 0;
    }
    let global_loader = new_global_ref(env, class_loader);
    if global_loader.is_null() || exception_pending(env) {
        throw_refusal(env, "could not retain Android ClassLoader for app.rs");
        return 0;
    }
    let Some(wake) = owner_wake(env, waker) else {
        delete_global_ref(env, global_loader);
        return 0;
    };
    let soname = if path.is_null() {
        c"libexact_app_code.so".to_owned()
    } else if cfg!(not(exact_app_code_dev)) {
        delete_global_ref(env, global_loader);
        throw_refusal(env, "this app opens only the app.rs library in its APK");
        return 0;
    } else {
        let Some(text) = try_read_jstring(env, path) else {
            delete_global_ref(env, global_loader);
            return 0;
        };
        match CString::new(text) {
            Ok(c) => c,
            Err(_) => {
                delete_global_ref(env, global_loader);
                throw_refusal(env, "invalid compiled app library path");
                return 0;
            }
        }
    };
    let handle = libc::dlopen(soname.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
    if handle.is_null() {
        let why = dlerror_message();
        delete_global_ref(env, global_loader);
        throw_refusal(env, &format!("could not open compiled app library: {why}"));
        return 0;
    }
    let sym = libc::dlsym(handle, c"exact_app_libraries".as_ptr() as *const c_char);
    if sym.is_null() {
        let why = dlerror_message();
        delete_global_ref(env, global_loader);
        throw_refusal(
            env,
            &format!("compiled app library lacks exact_app_libraries: {why}"),
        );
        return 0;
    }
    let entry: AppEntry = std::mem::transmute(sym);
    let app = entry();
    if app.is_null() {
        delete_global_ref(env, global_loader);
        throw_refusal(env, "exact_app_libraries returned null");
        return 0;
    }
    // The library can keep it until the process ends (`exact_library.h`), so each window leaves one.
    let platform: &'static abi::Platform = Box::leak(Box::new(abi::Platform {
        java_vm: vm as *mut c_void,
        class_loader: global_loader,
    }));
    if let Err(why) = session.install_app_libraries(&*app, platform, wake, now_ms.max(0) as u64) {
        throw_refusal(env, &format!("could not open compiled app library: {why}"));
        return 0;
    }
    1
});

session_jni!(Java_exact_android_AppCodeNative_wake(
    _env, session: &mut Session, now_ms: JLong,
) -> JBoolean, fallback(0) {
    u8::from(session.wake_app_libraries(now_ms.max(0) as u64))
});

session_jni!(Java_exact_android_AppCodeNative_wakeFrame(
    _env, session: &mut Session, now_ms: JLong,
) -> JBoolean, fallback(0) {
    u8::from(session.wake_app_libraries_frame(now_ms.max(0) as u64))
});

session_jni!(Java_exact_android_AppCodeNative_hasPendingLatest(
    _env, session: &mut Session,
) -> JBoolean, fallback(0) {
    u8::from(session.has_pending_latest_streams())
});
