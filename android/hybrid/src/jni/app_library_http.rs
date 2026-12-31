//! JNI bridge connecting compiled app libraries to Android's per-opening pooled streaming HTTP
//! client (`LibraryHttpFactory` / `LibraryHttpPool`) and `JobScheduler` background transfer manager
//! (`LibraryTransferManager`, LLP 1279 step 2 & step 5b).

use super::raw::{exception_pending, read_byte_array, throw_refusal};
use super::{
    clear_exception, delete_global_ref, delete_local_ref, env_fn, new_global_ref, new_jstring,
    read_jstring, JBoolean, JByte, JByteArray, JClass, JInt, JLong, JMethodId, JNIEnv, JObject,
    JSize, JValue, JavaVM, ScopedEnv, FN_CALL_VOID_METHOD_A, FN_GET_JAVA_VM, FN_GET_METHOD_ID,
    FN_GET_OBJECT_CLASS, FN_NEW_DIRECT_BYTE_BUFFER, JNI_OK,
};
use crate::library_http::{
    decode_transfer_op_error, encode_head, encode_transfer_spec, parse_transfer_info,
    parse_transfer_list, parse_transfer_update, PoolState, BODY_BYTES, BODY_FILE, BODY_NONE,
    BODY_STREAM, DEST_FILE, DEST_STREAM, FLAG_REPORT_PROGRESS,
};
use crate::Session;
use exact_service_http::{
    AsyncHttpClient, BackgroundTransferBackend, HopBody, HopDest, HopError, HopEvent, HopRequest,
    HopTimeout, NetErrorKind, OnHopEvent, OnTransferUpdate, TransferInfo, TransferOpError,
    TransferSpec,
};
use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr;
use std::sync::{Arc, Mutex};

const FN_CALL_OBJECT_METHOD_A: usize = 36;
const FN_CALL_BOOLEAN_METHOD_A: usize = 39;
const FN_GET_BYTE_ARRAY_REGION: usize = 200;
const FN_GET_DIRECT_BUFFER_ADDRESS: usize = 230;
const FN_GET_DIRECT_BUFFER_CAPACITY: usize = 231;

struct JniPoolFactory {
    vm: JavaVM,
    factory_ref: JObject,
    open_method: JMethodId,
    open_transfers_method: Option<JMethodId>,
}

unsafe impl Send for JniPoolFactory {}
unsafe impl Sync for JniPoolFactory {}

impl Drop for JniPoolFactory {
    fn drop(&mut self) {
        if let Some(guard) = unsafe { ScopedEnv::attach(self.vm) } {
            unsafe { delete_global_ref(guard.raw(), self.factory_ref) };
        }
    }
}

struct JniPooledClient {
    vm: JavaVM,
    pool_ref: JObject,
    start_method: JMethodId,
    read_next_method: JMethodId,
    push_body_method: JMethodId,
    cancel_method: JMethodId,
    close_method: JMethodId,
    state: Arc<PoolState>,
}

unsafe impl Send for JniPooledClient {}
unsafe impl Sync for JniPooledClient {}

struct TransferListenerState {
    listener: Mutex<Option<OnTransferUpdate>>,
}

struct JniTransferBackend {
    vm: JavaVM,
    mgr_ref: JObject,
    start_method: JMethodId,
    list_method: JMethodId,
    status_method: JMethodId,
    cancel_method: JMethodId,
    forget_method: JMethodId,
    close_method: JMethodId,
    state: Arc<TransferListenerState>,
}

unsafe impl Send for JniTransferBackend {}
unsafe impl Sync for JniTransferBackend {}

unsafe fn get_method(env: JNIEnv, obj: JObject, name: &[u8], sig: &[u8]) -> Option<JMethodId> {
    let get_class: extern "C" fn(JNIEnv, JObject) -> JClass =
        std::mem::transmute(env_fn(env, FN_GET_OBJECT_CLASS));
    let get_method: extern "C" fn(JNIEnv, JClass, *const i8, *const i8) -> JMethodId =
        std::mem::transmute(env_fn(env, FN_GET_METHOD_ID));
    let cls = get_class(env, obj);
    if cls.is_null() {
        if exception_pending(env) {
            clear_exception(env);
        }
        return None;
    }
    let id = get_method(env, cls, name.as_ptr().cast(), sig.as_ptr().cast());
    delete_local_ref(env, cls);
    if exception_pending(env) {
        clear_exception(env);
        return None;
    }
    (!id.is_null()).then_some(id)
}

unsafe fn call_close_on_local(env: JNIEnv, obj: JObject, close_method: Option<JMethodId>) -> bool {
    let Some(mid) = close_method else {
        return false;
    };
    let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) =
        std::mem::transmute(env_fn(env, FN_CALL_VOID_METHOD_A));
    call(env, obj, mid, ptr::null());
    if exception_pending(env) {
        clear_exception(env);
        return false;
    }
    true
}

impl JniPoolFactory {
    fn open_client(&self) -> Result<Arc<dyn AsyncHttpClient>, String> {
        let guard = unsafe { ScopedEnv::attach(self.vm) }
            .ok_or("could not attach JVM thread for HTTP pool")?;
        let env = guard.raw();
        let state = PoolState::new();
        let ctx_ptr = Arc::into_raw(state.clone());
        let ctx = ctx_ptr as usize as i64;
        unsafe {
            let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) -> JObject =
                std::mem::transmute(env_fn(env, FN_CALL_OBJECT_METHOD_A));
            let arg = JValue { j: ctx };
            let local_pool = call(env, self.factory_ref, self.open_method, &arg);
            if exception_pending(env) || local_pool.is_null() {
                if exception_pending(env) {
                    clear_exception(env);
                }
                if !local_pool.is_null() {
                    delete_local_ref(env, local_pool);
                }
                drop(Arc::from_raw(ctx_ptr));
                return Err("Android HTTP pool failed to open".into());
            }
            let start_method = get_method(
                env,
                local_pool,
                b"start\0",
                b"(JLjava/nio/ByteBuffer;ILjava/nio/ByteBuffer;JJILjava/nio/ByteBuffer;IJZ)V\0",
            );
            let read_next_method = get_method(env, local_pool, b"readNext\0", b"(J)V\0");
            let push_body_method = get_method(
                env,
                local_pool,
                b"pushBody\0",
                b"(JLjava/nio/ByteBuffer;Z)V\0",
            );
            let cancel_method = get_method(env, local_pool, b"cancel\0", b"(J)V\0");
            let close_method = get_method(env, local_pool, b"close\0", b"()V\0");
            let global_pool = new_global_ref(env, local_pool);
            if exception_pending(env) {
                clear_exception(env);
            }
            let (
                Some(start_method),
                Some(read_next_method),
                Some(push_body_method),
                Some(cancel_method),
                Some(close_method),
            ) = (
                start_method,
                read_next_method,
                push_body_method,
                cancel_method,
                close_method,
            )
            else {
                // Close the live Kotlin pool so it releases `ctx_ptr` once (no double-free/UAF).
                let closed = call_close_on_local(env, local_pool, close_method);
                delete_local_ref(env, local_pool);
                if !global_pool.is_null() {
                    delete_global_ref(env, global_pool);
                }
                if !closed {
                    drop(Arc::from_raw(ctx_ptr));
                }
                return Err("Android LibraryHttpPool is missing required methods".into());
            };
            if global_pool.is_null() {
                let closed = call_close_on_local(env, local_pool, Some(close_method));
                delete_local_ref(env, local_pool);
                if !closed {
                    drop(Arc::from_raw(ctx_ptr));
                }
                return Err("could not retain Android LibraryHttpPool".into());
            }
            delete_local_ref(env, local_pool);
            Ok(Arc::new(JniPooledClient {
                vm: self.vm,
                pool_ref: global_pool,
                start_method,
                read_next_method,
                push_body_method,
                cancel_method,
                close_method,
                state,
            }))
        }
    }

    fn open_transfers(&self, grants: &str) -> Option<Arc<dyn BackgroundTransferBackend>> {
        let open_m = self.open_transfers_method?;
        let guard = unsafe { ScopedEnv::attach(self.vm) }?;
        let env = guard.raw();
        let state = Arc::new(TransferListenerState {
            listener: Mutex::new(None),
        });
        let ctx_ptr = Arc::into_raw(state.clone());
        let ctx = ctx_ptr as usize as i64;
        unsafe {
            let jgrants = new_jstring(env, grants);
            if exception_pending(env) || jgrants.is_null() {
                if exception_pending(env) {
                    clear_exception(env);
                }
                if !jgrants.is_null() {
                    delete_local_ref(env, jgrants);
                }
                drop(Arc::from_raw(ctx_ptr));
                return None;
            }
            let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) -> JObject =
                std::mem::transmute(env_fn(env, FN_CALL_OBJECT_METHOD_A));
            let args = [JValue { j: ctx }, JValue { l: jgrants }];
            let local_mgr = call(env, self.factory_ref, open_m, args.as_ptr());
            delete_local_ref(env, jgrants);
            if exception_pending(env) || local_mgr.is_null() {
                if exception_pending(env) {
                    clear_exception(env);
                }
                if !local_mgr.is_null() {
                    delete_local_ref(env, local_mgr);
                }
                drop(Arc::from_raw(ctx_ptr));
                return None;
            }
            let start_method =
                get_method(env, local_mgr, b"start\0", b"(Ljava/nio/ByteBuffer;)[B\0");
            let list_method = get_method(env, local_mgr, b"list\0", b"()[B\0");
            let status_method =
                get_method(env, local_mgr, b"status\0", b"(Ljava/lang/String;)[B\0");
            let cancel_method = get_method(env, local_mgr, b"cancel\0", b"(Ljava/lang/String;)Z\0");
            let forget_method = get_method(env, local_mgr, b"forget\0", b"(Ljava/lang/String;)Z\0");
            let close_method = get_method(env, local_mgr, b"close\0", b"()V\0");
            let global_mgr = new_global_ref(env, local_mgr);
            if exception_pending(env) {
                clear_exception(env);
            }
            let (
                Some(start_method),
                Some(list_method),
                Some(status_method),
                Some(cancel_method),
                Some(forget_method),
                Some(close_method),
            ) = (
                start_method,
                list_method,
                status_method,
                cancel_method,
                forget_method,
                close_method,
            )
            else {
                let closed = call_close_on_local(env, local_mgr, close_method);
                delete_local_ref(env, local_mgr);
                if !global_mgr.is_null() {
                    delete_global_ref(env, global_mgr);
                }
                if !closed {
                    drop(Arc::from_raw(ctx_ptr));
                }
                return None;
            };
            if global_mgr.is_null() {
                let closed = call_close_on_local(env, local_mgr, Some(close_method));
                delete_local_ref(env, local_mgr);
                if !closed {
                    drop(Arc::from_raw(ctx_ptr));
                }
                return None;
            }
            delete_local_ref(env, local_mgr);
            Some(Arc::new(JniTransferBackend {
                vm: self.vm,
                mgr_ref: global_mgr,
                start_method,
                list_method,
                status_method,
                cancel_method,
                forget_method,
                close_method,
                state,
            }))
        }
    }
}

impl AsyncHttpClient for JniPooledClient {
    fn start(&self, id: u64, req: HopRequest, on_event: OnHopEvent) {
        self.state.insert(id, on_event);
        let head = encode_head(&req.url, req.method.as_str(), &req.headers);
        let (mut timeout_kind, timeout_ms) = match req.timeout {
            HopTimeout::Idle => (0i32, 0i64),
            HopTimeout::None => (1i32, 0i64),
            HopTimeout::LimitMs(ms) => (2i32, ms.min(i64::MAX as u64) as i64),
        };
        if req.report_progress {
            timeout_kind |= FLAG_REPORT_PROGRESS;
        }
        let owned_path: Vec<u8>;
        let (body_kind, body_slice, body_offset, body_length): (i32, &[u8], i64, i64) =
            match &req.body {
                HopBody::Empty => (BODY_NONE, &[], 0, 0),
                HopBody::Bytes(b) => (
                    BODY_BYTES,
                    b.as_ref(),
                    0,
                    i64::try_from(b.len()).unwrap_or(i64::MAX),
                ),
                HopBody::Stream { length } => (
                    BODY_STREAM,
                    &[],
                    0,
                    length.map_or(-1, |n| i64::try_from(n).unwrap_or(i64::MAX)),
                ),
                HopBody::File {
                    path,
                    start,
                    length,
                } => {
                    owned_path = path.as_bytes().to_vec();
                    (
                        BODY_FILE,
                        owned_path.as_slice(),
                        i64::try_from(*start).unwrap_or(i64::MAX),
                        length.map_or(-1, |n| i64::try_from(n).unwrap_or(i64::MAX)),
                    )
                }
            };
        let (dest_kind, dest_bytes): (i32, &[u8]) = match &req.dest {
            HopDest::Stream => (DEST_STREAM, &[]),
            HopDest::File { path } => (DEST_FILE, path.as_bytes()),
        };

        let Some(guard) = (unsafe { ScopedEnv::attach(self.vm) }) else {
            if let Some(sink) = self.state.remove(id) {
                sink(HopEvent::Failed(HopError::new(
                    NetErrorKind::Other,
                    "could not attach JVM thread for HTTP request",
                )));
            }
            return;
        };
        let env = guard.raw();
        unsafe {
            let lend: extern "C" fn(JNIEnv, *const u8, JLong) -> JObject =
                std::mem::transmute(env_fn(env, FN_NEW_DIRECT_BYTE_BUFFER));
            let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) =
                std::mem::transmute(env_fn(env, FN_CALL_VOID_METHOD_A));
            let empty_anchor: u8 = 0;
            let ptr_or_anchor = |s: &[u8]| {
                if s.is_empty() {
                    &empty_anchor as *const u8
                } else {
                    s.as_ptr()
                }
            };
            let head_buf = lend(env, ptr_or_anchor(&head), head.len() as JLong);
            let mut failed = exception_pending(env) || head_buf.is_null();
            if exception_pending(env) {
                clear_exception(env);
            }
            let body_buf = if failed {
                ptr::null_mut()
            } else {
                let b = lend(env, ptr_or_anchor(body_slice), body_slice.len() as JLong);
                if exception_pending(env) || b.is_null() {
                    if exception_pending(env) {
                        clear_exception(env);
                    }
                    failed = true;
                }
                b
            };
            let dest_buf = if failed {
                ptr::null_mut()
            } else {
                let b = lend(env, ptr_or_anchor(dest_bytes), dest_bytes.len() as JLong);
                if exception_pending(env) || b.is_null() {
                    if exception_pending(env) {
                        clear_exception(env);
                    }
                    failed = true;
                }
                b
            };
            if !failed {
                let args = [
                    JValue { j: id as i64 },
                    JValue { l: head_buf },
                    JValue { i: body_kind },
                    JValue { l: body_buf },
                    JValue { j: body_offset },
                    JValue { j: body_length },
                    JValue { i: dest_kind },
                    JValue { l: dest_buf },
                    JValue { i: timeout_kind },
                    JValue { j: timeout_ms },
                    JValue {
                        z: u8::from(req.writes),
                    },
                ];
                call(env, self.pool_ref, self.start_method, args.as_ptr());
                failed = exception_pending(env);
                if failed {
                    clear_exception(env);
                }
            }
            delete_local_ref(env, head_buf);
            delete_local_ref(env, body_buf);
            delete_local_ref(env, dest_buf);
            if failed {
                if let Some(sink) = self.state.remove(id) {
                    sink(HopEvent::Failed(HopError::new(
                        NetErrorKind::Other,
                        "Android HTTP request failed to start",
                    )));
                }
            }
        }
    }

    fn read_next(&self, id: u64) {
        let Some(guard) = (unsafe { ScopedEnv::attach(self.vm) }) else {
            return;
        };
        let env = guard.raw();
        unsafe {
            let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) =
                std::mem::transmute(env_fn(env, FN_CALL_VOID_METHOD_A));
            let arg = JValue { j: id as i64 };
            call(env, self.pool_ref, self.read_next_method, &arg);
            if exception_pending(env) {
                clear_exception(env);
            }
        }
    }

    fn push_body(&self, id: u64, chunk: Vec<u8>, eof: bool) {
        let Some(guard) = (unsafe { ScopedEnv::attach(self.vm) }) else {
            return;
        };
        let env = guard.raw();
        unsafe {
            let lend: extern "C" fn(JNIEnv, *const u8, JLong) -> JObject =
                std::mem::transmute(env_fn(env, FN_NEW_DIRECT_BYTE_BUFFER));
            let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) =
                std::mem::transmute(env_fn(env, FN_CALL_VOID_METHOD_A));
            let empty_anchor: u8 = 0;
            let ptr = if chunk.is_empty() {
                &empty_anchor as *const u8
            } else {
                chunk.as_ptr()
            };
            let buf = lend(env, ptr, chunk.len() as JLong);
            if exception_pending(env) {
                clear_exception(env);
                delete_local_ref(env, buf);
                return;
            }
            if !buf.is_null() {
                let args = [
                    JValue { j: id as i64 },
                    JValue { l: buf },
                    JValue { z: u8::from(eof) },
                ];
                call(env, self.pool_ref, self.push_body_method, args.as_ptr());
                if exception_pending(env) {
                    clear_exception(env);
                }
                delete_local_ref(env, buf);
            }
        }
    }

    fn cancel(&self, id: u64) {
        self.state.remove(id);
        let Some(guard) = (unsafe { ScopedEnv::attach(self.vm) }) else {
            return;
        };
        let env = guard.raw();
        unsafe {
            let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) =
                std::mem::transmute(env_fn(env, FN_CALL_VOID_METHOD_A));
            let arg = JValue { j: id as i64 };
            call(env, self.pool_ref, self.cancel_method, &arg);
            if exception_pending(env) {
                clear_exception(env);
            }
        }
    }
}

impl Drop for JniPooledClient {
    fn drop(&mut self) {
        self.state.clear();
        if let Some(guard) = unsafe { ScopedEnv::attach(self.vm) } {
            let env = guard.raw();
            unsafe {
                let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) =
                    std::mem::transmute(env_fn(env, FN_CALL_VOID_METHOD_A));
                call(env, self.pool_ref, self.close_method, ptr::null());
                if exception_pending(env) {
                    clear_exception(env);
                }
                delete_global_ref(env, self.pool_ref);
            }
        }
    }
}

impl BackgroundTransferBackend for JniTransferBackend {
    fn set_listener(&self, on_update: OnTransferUpdate) {
        *self
            .state
            .listener
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(on_update);
    }

    fn start(&self, spec: TransferSpec) -> Result<TransferInfo, TransferOpError> {
        let encoded = encode_transfer_spec(&spec);
        let guard = unsafe { ScopedEnv::attach(self.vm) }.ok_or_else(|| {
            TransferOpError::transfer("could not attach JVM thread for background transfer")
        })?;
        let env = guard.raw();
        let raw = unsafe {
            let lend: extern "C" fn(JNIEnv, *const u8, JLong) -> JObject =
                std::mem::transmute(env_fn(env, FN_NEW_DIRECT_BYTE_BUFFER));
            let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) -> JByteArray =
                std::mem::transmute(env_fn(env, FN_CALL_OBJECT_METHOD_A));
            let buf = lend(env, encoded.as_ptr(), encoded.len() as JLong);
            if exception_pending(env) || buf.is_null() {
                if exception_pending(env) {
                    clear_exception(env);
                }
                delete_local_ref(env, buf);
                return Err(TransferOpError::transfer(
                    "could not allocate transfer spec buffer",
                ));
            }
            let arg = JValue { l: buf };
            let out = call(env, self.mgr_ref, self.start_method, &arg);
            delete_local_ref(env, buf);
            if exception_pending(env) {
                clear_exception(env);
                if !out.is_null() {
                    delete_local_ref(env, out);
                }
                return Err(TransferOpError::transfer(
                    "Android background transfer failed to start",
                ));
            }
            let bytes = read_byte_array(env, out).unwrap_or_default();
            if exception_pending(env) {
                clear_exception(env);
            }
            delete_local_ref(env, out);
            bytes
        };
        if raw.is_empty() {
            return Err(TransferOpError::transfer(
                "empty response from Android background transfer",
            ));
        }
        if raw[0] != 1 {
            return Err(decode_transfer_op_error(
                String::from_utf8_lossy(&raw[1..]).into_owned(),
            ));
        }
        parse_transfer_info(&raw[1..]).map_err(TransferOpError::transfer)
    }

    fn list(&self) -> Result<Vec<TransferInfo>, TransferOpError> {
        let guard = unsafe { ScopedEnv::attach(self.vm) }.ok_or_else(|| {
            TransferOpError::transfer("could not attach JVM thread for transfer list")
        })?;
        let env = guard.raw();
        let raw = unsafe {
            let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) -> JByteArray =
                std::mem::transmute(env_fn(env, FN_CALL_OBJECT_METHOD_A));
            let out = call(env, self.mgr_ref, self.list_method, ptr::null());
            if exception_pending(env) {
                clear_exception(env);
                if !out.is_null() {
                    delete_local_ref(env, out);
                }
                return Err(TransferOpError::transfer("Android transfer list failed"));
            }
            let bytes = read_byte_array(env, out).unwrap_or_default();
            if exception_pending(env) {
                clear_exception(env);
            }
            delete_local_ref(env, out);
            bytes
        };
        parse_transfer_list(&raw).map_err(TransferOpError::transfer)
    }

    fn status(&self, id: &str) -> Result<Option<TransferInfo>, TransferOpError> {
        let guard = unsafe { ScopedEnv::attach(self.vm) }.ok_or_else(|| {
            TransferOpError::transfer("could not attach JVM thread for transfer status")
        })?;
        let env = guard.raw();
        let raw = unsafe {
            let jid = new_jstring(env, id);
            if exception_pending(env) || jid.is_null() {
                if exception_pending(env) {
                    clear_exception(env);
                }
                delete_local_ref(env, jid);
                return Err(TransferOpError::transfer(
                    "could not allocate transfer id string",
                ));
            }
            let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) -> JByteArray =
                std::mem::transmute(env_fn(env, FN_CALL_OBJECT_METHOD_A));
            let arg = JValue { l: jid };
            let out = call(env, self.mgr_ref, self.status_method, &arg);
            delete_local_ref(env, jid);
            if exception_pending(env) {
                clear_exception(env);
                if !out.is_null() {
                    delete_local_ref(env, out);
                }
                return Err(TransferOpError::transfer("Android transfer status failed"));
            }
            let bytes = read_byte_array(env, out).unwrap_or_default();
            if exception_pending(env) {
                clear_exception(env);
            }
            delete_local_ref(env, out);
            bytes
        };
        if raw.is_empty() {
            Ok(None)
        } else {
            Ok(Some(
                parse_transfer_info(&raw).map_err(TransferOpError::transfer)?,
            ))
        }
    }

    fn cancel(&self, id: &str) -> Result<bool, TransferOpError> {
        self.call_bool_id(id, self.cancel_method, "Android transfer cancel failed")
    }

    fn forget(&self, id: &str) -> Result<bool, TransferOpError> {
        self.call_bool_id(id, self.forget_method, "Android transfer forget failed")
    }
}

impl JniTransferBackend {
    fn call_bool_id(
        &self,
        id: &str,
        method: JMethodId,
        err_msg: &str,
    ) -> Result<bool, TransferOpError> {
        let guard = unsafe { ScopedEnv::attach(self.vm) }.ok_or_else(|| {
            TransferOpError::transfer("could not attach JVM thread for transfer op")
        })?;
        let env = guard.raw();
        unsafe {
            let jid = new_jstring(env, id);
            if exception_pending(env) || jid.is_null() {
                if exception_pending(env) {
                    clear_exception(env);
                }
                delete_local_ref(env, jid);
                return Err(TransferOpError::transfer(
                    "could not allocate transfer id string",
                ));
            }
            let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) -> JBoolean =
                std::mem::transmute(env_fn(env, FN_CALL_BOOLEAN_METHOD_A));
            let arg = JValue { l: jid };
            let ok = call(env, self.mgr_ref, method, &arg) != 0;
            delete_local_ref(env, jid);
            if exception_pending(env) {
                clear_exception(env);
                return Err(TransferOpError::transfer(err_msg));
            }
            Ok(ok)
        }
    }
}

impl Drop for JniTransferBackend {
    fn drop(&mut self) {
        *self
            .state
            .listener
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        if let Some(guard) = unsafe { ScopedEnv::attach(self.vm) } {
            let env = guard.raw();
            unsafe {
                let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) =
                    std::mem::transmute(env_fn(env, FN_CALL_VOID_METHOD_A));
                call(env, self.mgr_ref, self.close_method, ptr::null());
                if exception_pending(env) {
                    clear_exception(env);
                }
                delete_global_ref(env, self.mgr_ref);
            }
        }
    }
}

/// What a Kotlin `LibraryHttpFactory` gives one opened app library: its pooled client, the app's
/// folder for replies saved to files, and the background transfers.
pub(crate) struct JniLibraryHttp {
    pub(crate) make_client: Arc<exact_library_session::network::MakeClient>,
    pub(crate) data_dir: Option<PathBuf>,
    pub(crate) make_transfers: Arc<crate::app_library::MakeTransfers>,
}

/// Reads a `LibraryHttpFactory`, so that a window and a background wake share one transport (`P11`).
pub(crate) unsafe fn factory_from_jni(
    env: JNIEnv,
    factory: JObject,
) -> Result<JniLibraryHttp, String> {
    if factory.is_null() {
        return Err("provide an Android LibraryHttpFactory".into());
    }
    let mut vm: JavaVM = ptr::null();
    let get_vm: extern "C" fn(JNIEnv, *mut JavaVM) -> JInt =
        std::mem::transmute(env_fn(env, FN_GET_JAVA_VM));
    if get_vm(env, &mut vm) != JNI_OK || vm.is_null() {
        return Err("could not read JavaVM for LibraryHttpFactory".into());
    }
    let Some(open_method) = get_method(
        env,
        factory,
        b"open\0",
        b"(J)Lexact/android/LibraryHttpPool;\0",
    ) else {
        return Err("LibraryHttpFactory is missing open(long)".into());
    };
    let open_transfers_method = get_method(
        env,
        factory,
        b"openTransfers\0",
        b"(JLjava/lang/String;)Lexact/android/LibraryTransferManager;\0",
    );
    let data_dir =
        get_method(env, factory, b"dataDir\0", b"()Ljava/lang/String;\0").and_then(|mid| {
            let call: extern "C" fn(JNIEnv, JObject, JMethodId, *const JValue) -> JObject =
                std::mem::transmute(env_fn(env, FN_CALL_OBJECT_METHOD_A));
            let s = call(env, factory, mid, ptr::null());
            if exception_pending(env) {
                clear_exception(env);
                if !s.is_null() {
                    delete_local_ref(env, s);
                }
                return None;
            }
            let out = read_jstring(env, s);
            if exception_pending(env) {
                clear_exception(env);
            }
            delete_local_ref(env, s);
            (!out.is_empty()).then(|| PathBuf::from(out))
        });
    let factory_ref = new_global_ref(env, factory);
    if factory_ref.is_null() || exception_pending(env) {
        if exception_pending(env) {
            clear_exception(env);
        }
        if !factory_ref.is_null() {
            delete_global_ref(env, factory_ref);
        }
        return Err("could not retain LibraryHttpFactory".into());
    }
    let factory = Arc::new(JniPoolFactory {
        vm,
        factory_ref,
        open_method,
        open_transfers_method,
    });
    let f_http = factory.clone();
    let f_transfers = factory;
    Ok(JniLibraryHttp {
        make_client: Arc::new(move || f_http.open_client()),
        data_dir,
        make_transfers: Arc::new(move |grants| f_transfers.open_transfers(grants)),
    })
}

session_jni!(Java_exact_android_LibraryHttpNative_install(
    env, session: &mut Session, factory: JObject,
) -> (), fallback(()) {
    match factory_from_jni(env, factory) {
        Ok(http) => session.install_library_http_with_options(
            http.make_client,
            http.data_dir,
            http.make_transfers,
        ),
        Err(why) => throw_refusal(env, &why),
    }
});

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_LibraryHttpNative_onEvent(
    env: JNIEnv,
    _class: JClass,
    pool_ctx: JLong,
    id: JLong,
    kind: JInt,
    status: JInt,
    data: JByteArray,
    extra: JLong,
) {
    if pool_ctx == 0 {
        return;
    }
    let state = &*(pool_ctx as usize as *const PoolState);
    let data_vec = if data.is_null() {
        Vec::new()
    } else {
        let v = read_byte_array(env, data).unwrap_or_default();
        if exception_pending(env) {
            clear_exception(env);
        }
        v
    };
    state.deliver(
        id as u64,
        kind,
        status.clamp(0, u16::MAX as i32) as u16,
        data_vec,
        extra,
    );
}

/// Zero-LOS-churn slice callback using `GetByteArrayRegion` directly out of a pooled Kotlin
/// `ByteArray` without allocating per-chunk 64 KiB arrays in ART Large Object Space.
#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_LibraryHttpNative_onEventSlice(
    env: JNIEnv,
    _class: JClass,
    pool_ctx: JLong,
    id: JLong,
    kind: JInt,
    status: JInt,
    data: JByteArray,
    offset: JInt,
    len: JInt,
    extra: JLong,
) {
    if pool_ctx == 0 {
        return;
    }
    let state = &*(pool_ctx as usize as *const PoolState);
    let mut vec = Vec::new();
    if !data.is_null() && offset >= 0 && len > 0 {
        let n = len as usize;
        vec.resize(n, 0);
        let get_region: extern "C" fn(JNIEnv, JByteArray, JSize, JSize, *mut JByte) =
            std::mem::transmute(env_fn(env, FN_GET_BYTE_ARRAY_REGION));
        get_region(env, data, offset, len, vec.as_mut_ptr().cast());
        if exception_pending(env) {
            clear_exception(env);
            vec.clear();
        }
    }
    state.deliver(
        id as u64,
        kind,
        status.clamp(0, u16::MAX as i32) as u16,
        vec,
        extra,
    );
}

/// Zero-LOS-churn direct `ByteBuffer` callback using `GetDirectBufferAddress` directly out of
/// `HttpEngine`'s pooled direct buffer.
#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_LibraryHttpNative_onEventBuffer(
    env: JNIEnv,
    _class: JClass,
    pool_ctx: JLong,
    id: JLong,
    kind: JInt,
    status: JInt,
    buffer: JObject,
    offset: JInt,
    len: JInt,
    extra: JLong,
) {
    if pool_ctx == 0 {
        return;
    }
    let state = &*(pool_ctx as usize as *const PoolState);
    let mut vec = Vec::new();
    if !buffer.is_null() && offset >= 0 && len > 0 {
        let get_addr: extern "C" fn(JNIEnv, JObject) -> *mut c_void =
            std::mem::transmute(env_fn(env, FN_GET_DIRECT_BUFFER_ADDRESS));
        let get_cap: extern "C" fn(JNIEnv, JObject) -> JLong =
            std::mem::transmute(env_fn(env, FN_GET_DIRECT_BUFFER_CAPACITY));
        let ptr = get_addr(env, buffer);
        let cap = get_cap(env, buffer);
        if exception_pending(env) {
            clear_exception(env);
        } else if !ptr.is_null() && cap > 0 {
            let start = offset as usize;
            let count = len as usize;
            if start
                .checked_add(count)
                .is_some_and(|end| end as i64 <= cap)
            {
                let slice = std::slice::from_raw_parts(ptr.cast::<u8>().add(start), count);
                vec = slice.to_vec();
            }
        }
    }
    state.deliver(
        id as u64,
        kind,
        status.clamp(0, u16::MAX as i32) as u16,
        vec,
        extra,
    );
}

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_LibraryHttpNative_release(
    _env: JNIEnv,
    _class: JClass,
    pool_ctx: JLong,
) {
    if pool_ctx != 0 {
        drop(Arc::from_raw(pool_ctx as usize as *const PoolState));
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_LibraryHttpNative_transferUpdate(
    env: JNIEnv,
    _class: JClass,
    mgr_ctx: JLong,
    payload: JByteArray,
) {
    if mgr_ctx == 0 || payload.is_null() {
        return;
    }
    let state = &*(mgr_ctx as usize as *const TransferListenerState);
    let listener = state
        .listener
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let Some(listener) = listener else { return };
    let bytes = read_byte_array(env, payload).unwrap_or_default();
    if exception_pending(env) {
        clear_exception(env);
        return;
    }
    if let Some(update) = parse_transfer_update(&bytes) {
        listener(update);
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_exact_android_LibraryHttpNative_releaseTransfers(
    _env: JNIEnv,
    _class: JClass,
    mgr_ctx: JLong,
) {
    if mgr_ctx != 0 {
        drop(Arc::from_raw(
            mgr_ctx as usize as *const TransferListenerState,
        ));
    }
}
