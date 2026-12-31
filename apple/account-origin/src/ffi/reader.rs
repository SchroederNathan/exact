//! Each URLSession delegate owns one producer. Only the door releases the head
//! to the actor. The reader then owns the task until EOF or cancellation.
use super::*;

/// # Safety
/// The host borrows a live request before starting its task.
#[no_mangle]
pub unsafe extern "C" fn exact_account_origin_streaming(done: *const c_void) -> bool {
    (*done.cast::<CarrierRequest<Pending>>()).1.stream.is_some()
}

/// # Safety
/// The serial delegate borrows the request before completion. Data holds len bytes.
#[no_mangle]
pub unsafe extern "C" fn exact_account_origin_part(
    done: *mut c_void,
    status: u16,
    data: *const u8,
    len: usize,
) -> bool {
    let pending = &mut (*done.cast::<CarrierRequest<Pending>>()).1;
    let Some(stream) = &mut pending.stream else {
        return false;
    };
    let data = bytes(data, len);
    if status == 0 {
        return data.chunks(64 * 1024).all(|chunk| stream.write(chunk));
    }
    let Some(headers) = decode_headers(data) else {
        return false;
    };
    let Some(answer) = pending.done.take() else {
        return false;
    };
    let reply = Answer::Response {
        status,
        headers,
        body: Vec::new(),
    }
    .without_bearer(stream.bearer.as_deref());
    stream.head(reply, answer)
}

#[test]
fn the_head_releases_the_reader_and_cancelling_it_drops_the_task() {
    use std::io::Read;
    use std::os::unix::net::UnixStream;
    let (relay, mut peer) = UnixStream::pair().unwrap();
    peer.set_nonblocking(true).unwrap();
    let (channel, body) = std::sync::mpsc::channel();
    let (send, head) = std::sync::mpsc::channel();
    let pending = Pending {
        done: Some(Box::new(move |answer| send.send(answer).unwrap())),
        proxy: 0,
        stream: Some(Stream::new((channel, Box::new(relay)), &[])),
    };
    let done = Box::into_raw(Box::new(CarrierRequest(None, pending))).cast();
    // SAFETY: One serial delegate borrows the request until its terminal callback.
    unsafe {
        assert!(exact_account_origin_streaming(done));
        assert!(exact_account_origin_part(done, 200, std::ptr::null(), 0));
        assert!(matches!(
            head.try_recv(),
            Ok(Answer::Response { status: 200, .. })
        ));
        let (parts, owner) = body.try_recv().unwrap();
        assert!(exact_account_origin_part(done, 0, std::ptr::null(), 0));
        let bytes = vec![b'a'; 65537];
        assert!(exact_account_origin_part(
            done,
            0,
            bytes.as_ptr(),
            bytes.len()
        ));
        assert_eq!(parts.try_recv().unwrap().len(), 65536);
        assert_eq!(parts.try_recv().unwrap(), b"a");
        assert_eq!(
            peer.read(&mut [0]).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        drop(owner);
        assert_eq!(peer.read(&mut [0]).unwrap(), 0);
        exact_account_origin_answered(done, -3, std::ptr::null(), 0, std::ptr::null(), 0);
        assert!(parts.recv().is_err());
    }
}

#[test]
fn a_rejected_head_never_opens_the_body() {
    for status in [401, 200] {
        let (channel, body) = std::sync::mpsc::channel();
        let (send, head) = std::sync::mpsc::channel();
        let headers = [("Authorization".into(), "Bearer echoed".into())];
        let pending = Pending {
            done: Some(Box::new(move |answer| send.send(answer).unwrap())),
            proxy: 0,
            stream: Some(Stream::new((channel, Box::new(())), &headers)),
        };
        let done = Box::into_raw(Box::new(CarrierRequest(None, pending))).cast();
        let fields = encode_headers(&headers);
        // SAFETY: One delegate sends the head and completes the request once.
        unsafe {
            let accepted = exact_account_origin_part(done, status, fields.as_ptr(), fields.len());
            exact_account_origin_answered(done, -3, std::ptr::null(), 0, std::ptr::null(), 0);
            assert!(!accepted);
        }
        assert!(body.try_recv().is_err());
        match head.try_recv().unwrap() {
            Answer::Response {
                status: 401, body, ..
            } => assert!(body.is_empty()),
            Answer::Failed { .. } => assert_eq!(status, 200),
            _ => panic!("unexpected response"),
        }
    }
}
