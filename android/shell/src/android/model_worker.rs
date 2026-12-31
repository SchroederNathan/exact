//! Only acquire borrows the Activity, under ExactWorldSurface.handleLock.
use super::Activity;
use crate::models::Worker;
use jni::errors::{Result, ThrowRuntimeExAndDefault};
use jni::objects::{JByteArray, JClass, JString};
use jni::sys::jlong;
use jni::sys::jstring;
use jni::{jni_str, Env, EnvUnowned, NativeMethod};
use std::ffi::c_void;

unsafe extern "system" fn acquire(_: EnvUnowned<'_>, _: JClass<'_>, handle: jlong) -> jlong {
    // SAFETY: WorldModels holds the view lock and passes its live, nonzero handle.
    let activity = unsafe { &*(handle as *const Activity) };
    activity
        .models
        .worker()
        .map_or(0, |worker| Box::into_raw(Box::new(worker)) as jlong)
}

unsafe extern "system" fn submit<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
    worker: jlong,
    place: JString<'local>,
    bytes: JByteArray<'local>,
) -> jstring {
    // SAFETY: the private Java caller transfers the result of acquire exactly once.
    let worker = unsafe { Box::from_raw(worker as *mut Worker) };
    env.with_env(|env| -> Result<jstring> {
        let place = place.try_to_string(env)?;
        let bundle = if bytes.is_null() {
            None
        } else {
            if bytes.len(env)? > 96 << 20 {
                return Ok(env
                    .new_string("Load a model bundle of at most 96 MiB.")?
                    .into_raw());
            }
            Some(env.convert_byte_array(&bytes)?)
        };
        let answer = worker(&place, bundle).and_then(|reply| {
            reply
                .recv()
                .unwrap_or_else(|_| Err("The world closed. Reopen the preview.".into()))
        });
        match answer {
            Ok(shown) if shown != bytes.is_null() => Ok(std::ptr::null_mut()),
            Ok(_) => Ok(env
                .new_string("The world answered a different model operation.")?
                .into_raw()),
            Err(why) => Ok(env.new_string(why)?.into_raw()),
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

pub(super) fn register<'local>(
    env: &mut Env<'local>,
    register_surface: impl FnOnce(&mut Env<'local>) -> Result<()>,
) -> Result<()> {
    register_surface(env)?;
    let class = env.find_class(jni_str!("dev/exact/shell/WorldModels"))?;
    // SAFETY: these are the two static native signatures in WorldModels.java.
    unsafe {
        env.register_native_methods(
            &class,
            &[
                NativeMethod::from_raw_parts(
                    jni_str!("acquire"),
                    jni_str!("(J)J"),
                    acquire as *mut c_void,
                ),
                NativeMethod::from_raw_parts(
                    jni_str!("submit"),
                    jni_str!("(JLjava/lang/String;[B)Ljava/lang/String;"),
                    submit as *mut c_void,
                ),
            ],
        )
    }
}
