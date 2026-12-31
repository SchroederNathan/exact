//! Head-to-head macOS HTTPS (TLS 1.3 + HTTP/2 + HTTP/1.1) and WSS benchmark comparing Exact's
//! `LibraryHttpPool` + `LibrarySocketsPool` (through `ApplePooledClient` & `AppleSocketsClient`,
//! plus full `exact_library_session` / `exact_app::http`) against raw `URLSession` and
//! `URLSessionWebSocketTask` (LLP 1279 step 5b).
//!
//! Run in release mode:
//!   CARGO_TARGET_DIR=target/cfg RUSTFLAGS='--cfg exact_app_library --cfg exact_app_http --cfg exact_app_sockets' \
//!     cargo test --offline --release -p exact-apple-session --lib library_http::bench -- --ignored --nocapture

use super::{open_client_from_hooks, tests::NodeServer, ExactLibraryHttpHooks};
use crate::library_sockets::{open_client as open_ws_client, ExactLibrarySocketsHooks};
use exact_grants::{HttpMethod, Origin};
use exact_service_http::{HopBody, HopDest, HopEvent, HopRequest, HopTimeout};
use exact_service_sockets::{SocketOpenRequest, WsEvent, WsFrame, WsMessageKind};
use std::ffi::CString;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

const ONE_GIB: usize = 1024 * 1024 * 1024;
const CHUNK_BYTES: usize = 256 * 1024;
const WS_COUNT: usize = 10_000;
const OPEN_SOCKETS: usize = 100;

const NODE_SERVER_JS: &str = r#"
const fs = require('node:fs');
const http2 = require('node:http2');
const crypto = require('node:crypto');

const leafPem = fs.readFileSync(process.env.LEAF_PEM);
const keyDer = fs.readFileSync(process.env.LEAF_KEY_DER);
const key = crypto.createPrivateKey({ key: keyDer, format: 'der', type: 'pkcs8' }).export({ type: 'pkcs8', format: 'pem' });
const ONE_GIB = 1024 * 1024 * 1024;
const BLOCK = Buffer.alloc(256 * 1024, 0x44);

function send1Gb(res) {
  res.writeHead(200, { 'content-length': String(ONE_GIB) });
  let remaining = ONE_GIB;
  function pump() {
    while (remaining > 0) {
      const slice = remaining >= BLOCK.length ? BLOCK : BLOCK.subarray(0, remaining);
      remaining -= slice.length;
      if (!res.write(slice)) {
        res.once('drain', pump);
        return;
      }
    }
    res.end();
  }
  pump();
}

const server = http2.createSecureServer({ key, cert: leafPem, allowHTTP1: true }, (req, res) => {
  const url = req.url || '/';
  if (url === '/1b') {
    res.writeHead(200, { 'content-length': '1' });
    res.end('x');
    return;
  }
  if (url === '/1gb') {
    send1Gb(res);
    return;
  }
  if (url === '/upload') {
    let total = 0;
    req.on('data', (chunk) => { total += chunk.length; });
    req.on('end', () => {
      const msg = String(total);
      res.writeHead(200, { 'content-length': String(Buffer.byteLength(msg)) });
      res.end(msg);
    });
    return;
  }
  res.writeHead(404, { 'content-length': '0' });
  res.end();
});

server.on('upgrade', (req, socket) => {
  const keyHdr = req.headers['sec-websocket-key'];
  if (!keyHdr) { socket.destroy(); return; }
  socket.setNoDelay(true);
  const accept = crypto.createHash('sha1')
    .update(keyHdr + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11')
    .digest('base64');
  socket.write(
    'HTTP/1.1 101 Switching Protocols\r\n' +
    'Upgrade: websocket\r\n' +
    'Connection: Upgrade\r\n' +
    'Sec-WebSocket-Accept: ' + accept + '\r\n\r\n'
  );
  let buf = Buffer.alloc(0);
  socket.on('data', (chunk) => {
    buf = buf.length === 0 ? chunk : Buffer.concat([buf, chunk]);
    let off = 0;
    while (off + 2 <= buf.length) {
      const b0 = buf[off], b1 = buf[off + 1];
      const op = b0 & 0x0f;
      const masked = (b1 & 0x80) !== 0;
      let len = b1 & 0x7f;
      let pos = off + 2;
      if (len === 126) {
        if (pos + 2 > buf.length) break;
        len = buf.readUInt16BE(pos); pos += 2;
      } else if (len === 127) {
        if (pos + 8 > buf.length) break;
        len = Number(buf.readBigUInt64BE(pos)); pos += 8;
      }
      const need = pos + (masked ? 4 : 0) + len;
      if (need > buf.length) break;
      let payload;
      if (masked) {
        const m0 = buf[pos], m1 = buf[pos + 1], m2 = buf[pos + 2], m3 = buf[pos + 3];
        payload = Buffer.allocUnsafe(len);
        const src = pos + 4;
        for (let i = 0; i < len; i++) {
          const m = (i & 3) === 0 ? m0 : (i & 3) === 1 ? m1 : (i & 3) === 2 ? m2 : m3;
          payload[i] = buf[src + i] ^ m;
        }
      } else {
        payload = buf.subarray(pos, pos + len);
      }
      off = need;
      const replyOp = op === 0x9 ? 0xA : op;
      let hdr;
      if (len < 126) {
        hdr = Buffer.from([0x80 | replyOp, len]);
      } else if (len <= 0xffff) {
        hdr = Buffer.alloc(4);
        hdr[0] = 0x80 | replyOp; hdr[1] = 126; hdr.writeUInt16BE(len, 2);
      } else {
        hdr = Buffer.alloc(10);
        hdr[0] = 0x80 | replyOp; hdr[1] = 127; hdr.writeBigUInt64BE(BigInt(len), 2);
      }
      socket.write(Buffer.concat([hdr, payload]));
      if (op === 0x8) { socket.end(); return; }
    }
    buf = off === buf.length ? Buffer.alloc(0) : buf.subarray(off);
  });
});

server.listen(0, '127.0.0.1', () => {
  console.log('PORT:' + server.address().port);
});
"#;

const SWIFT_BENCH_HEADER: &str = r#"
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
typedef struct ExactLibraryHttpHooks {
  void *(*open)(void *, void (*)(void *, uint64_t, uint8_t, uint16_t, const uint8_t *, size_t, uint64_t), void (*)(void *));
  void (*start)(void *, uint64_t, const uint8_t *, size_t, uint8_t, const uint8_t *, size_t, uint64_t, int64_t, uint8_t, const uint8_t *, size_t, uint8_t, uint64_t);
  void (*read_next)(void *, uint64_t);
  void (*push_body)(void *, uint64_t, const uint8_t *, size_t, bool);
  void (*cancel)(void *, uint64_t);
  void (*close)(void *);
} ExactLibraryHttpHooks;
typedef struct ExactLibraryTransferHooks {
  void *(*open)(const uint8_t *, size_t, const uint8_t *, size_t, void *, void (*)(void *, const uint8_t *, size_t), void (*)(void *));
  void (*start)(void *, const uint8_t *, size_t, void *, void (*)(void *, bool, const uint8_t *, size_t));
  void (*list)(void *, void *, void (*)(void *, bool, const uint8_t *, size_t));
  void (*status)(void *, const uint8_t *, size_t, void *, void (*)(void *, bool, const uint8_t *, size_t));
  bool (*cancel)(void *, const uint8_t *, size_t);
  bool (*forget)(void *, const uint8_t *, size_t);
  void (*close)(void *);
} ExactLibraryTransferHooks;
bool exact_library_http_install(void *, const ExactLibraryHttpHooks *, const ExactLibraryTransferHooks *, const uint8_t *, size_t, const uint8_t *, size_t);
typedef struct ExactLibrarySocketsHooks {
  void *(*open)(void *, void (*)(void *, uint64_t, uint8_t, uint64_t, uint16_t, const uint8_t *, size_t, const uint8_t *, size_t), void (*)(void *));
  void (*connect)(void *, uint64_t, const uint8_t *, size_t);
  void (*send)(void *, uint64_t, uint64_t, uint8_t, const uint8_t *, size_t);
  void (*read)(void *, uint64_t, uint32_t);
  void (*close_socket)(void *, uint64_t, uint16_t, const uint8_t *, size_t);
  void (*drop_socket)(void *, uint64_t);
  void (*close_pool)(void *);
} ExactLibrarySocketsHooks;
bool exact_library_sockets_install(void *, const ExactLibrarySocketsHooks *);
"#;

const SWIFT_BENCH_BRIDGE: &str = r#"
import Foundation
import Security

@_cdecl("exact_library_http_install")
public func exactLibraryHttpInstallStub(
  _ worker: UnsafeMutableRawPointer?,
  _ http: UnsafePointer<ExactLibraryHttpHooks>?,
  _ transfers: UnsafePointer<ExactLibraryTransferHooks>?,
  _ d: UnsafePointer<UInt8>?, _ dl: Int, _ c: UnsafePointer<UInt8>?, _ cl: Int
) -> Bool { true }

@_cdecl("exact_library_sockets_install")
public func exactLibrarySocketsInstallStub(
  _ worker: UnsafeMutableRawPointer?,
  _ sockets: UnsafePointer<ExactLibrarySocketsHooks>?
) -> Bool { true }

@_cdecl("bench_http_open")
public func benchHttpOpen(
  _ ctx: UnsafeMutableRawPointer?,
  _ onEvent: (@convention(c) (UnsafeMutableRawPointer?, UInt64, UInt8, UInt16, UnsafePointer<UInt8>?, Int, UInt64) -> Void)?,
  _ release: (@convention(c) (UnsafeMutableRawPointer?) -> Void)?
) -> UnsafeMutableRawPointer? {
  openLibraryHTTP(ctx, onEvent, release)
}
@_cdecl("bench_http_start")
public func benchHttpStart(_ p: UnsafeMutableRawPointer?, _ id: UInt64, _ h: UnsafePointer<UInt8>?, _ hl: Int, _ bk: UInt8, _ b: UnsafePointer<UInt8>?, _ bl: Int, _ bs: UInt64, _ blo: Int64, _ dk: UInt8, _ dp: UnsafePointer<UInt8>?, _ dpl: Int, _ tk: UInt8, _ tm: UInt64) {
  startLibraryHTTP(p, id, h, hl, bk, b, bl, bs, blo, dk, dp, dpl, tk, tm)
}
@_cdecl("bench_http_read_next")
public func benchHttpReadNext(_ p: UnsafeMutableRawPointer?, _ id: UInt64) { readNextLibraryHTTP(p, id) }
@_cdecl("bench_http_push_body")
public func benchHttpPushBody(_ p: UnsafeMutableRawPointer?, _ id: UInt64, _ d: UnsafePointer<UInt8>?, _ dl: Int, _ eof: Bool) { pushBodyLibraryHTTP(p, id, d, dl, eof) }
@_cdecl("bench_http_cancel")
public func benchHttpCancel(_ p: UnsafeMutableRawPointer?, _ id: UInt64) { cancelLibraryHTTP(p, id) }
@_cdecl("bench_http_close")
public func benchHttpClose(_ p: UnsafeMutableRawPointer?) { closeLibraryHTTP(p) }

@_cdecl("bench_ws_open")
public func benchWsOpen(
  _ ctx: UnsafeMutableRawPointer?,
  _ onEvent: (@convention(c) (UnsafeMutableRawPointer?, UInt64, UInt8, UInt64, UInt16, UnsafePointer<UInt8>?, Int, UnsafePointer<UInt8>?, Int) -> Void)?,
  _ release: (@convention(c) (UnsafeMutableRawPointer?) -> Void)?
) -> UnsafeMutableRawPointer? {
  openLibrarySockets(ctx, onEvent, release)
}
@_cdecl("bench_ws_connect")
public func benchWsConnect(_ p: UnsafeMutableRawPointer?, _ id: UInt64, _ s: UnsafePointer<UInt8>?, _ sl: Int) { connectLibrarySocket(p, id, s, sl) }
@_cdecl("bench_ws_send")
public func benchWsSend(_ p: UnsafeMutableRawPointer?, _ id: UInt64, _ seq: UInt64, _ k: UInt8, _ b: UnsafePointer<UInt8>?, _ bl: Int) { sendLibrarySocket(p, id, seq, k, b, bl) }
@_cdecl("bench_ws_read_next")
public func benchWsReadNext(_ p: UnsafeMutableRawPointer?, _ id: UInt64, _ c: UInt32) { readLibrarySocket(p, id, c) }
@_cdecl("bench_ws_close_socket")
public func benchWsCloseSocket(_ p: UnsafeMutableRawPointer?, _ id: UInt64, _ code: UInt16, _ r: UnsafePointer<UInt8>?, _ rl: Int) { closeLibrarySocket(p, id, code, r, rl) }
@_cdecl("bench_ws_drop_socket")
public func benchWsDropSocket(_ p: UnsafeMutableRawPointer?, _ id: UInt64) { dropLibrarySocket(p, id) }
@_cdecl("bench_ws_close_pool")
public func benchWsClosePool(_ p: UnsafeMutableRawPointer?) { closeLibrarySockets(p) }

// Direct URLSession baseline (zero Exact code on the hot path).
final class DirectBenchDelegate: NSObject, URLSessionDataDelegate, URLSessionWebSocketDelegate, @unchecked Sendable {
  let caCert: SecCertificate?
  let lock = NSLock()
  var bytesGot = 0
  var dlSem: DispatchSemaphore?
  var dlErr: Error?

  init(caPath: String) {
    if let data = try? Data(contentsOf: URL(fileURLWithPath: caPath)) {
      self.caCert = SecCertificateCreateWithData(nil, data as CFData)
    } else {
      self.caCert = nil
    }
    super.init()
  }

  func urlSession(_ session: URLSession, didReceive challenge: URLAuthenticationChallenge, completionHandler: @escaping (URLSession.AuthChallengeDisposition, URLCredential?) -> Void) {
    if challenge.protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust,
       let trust = challenge.protectionSpace.serverTrust,
       let cert = caCert {
      SecTrustSetAnchorCertificates(trust, [cert] as CFArray)
      SecTrustSetAnchorCertificatesOnly(trust, true)
      if SecTrustEvaluateWithError(trust, nil) {
        completionHandler(.useCredential, URLCredential(trust: trust))
        return
      }
    }
    completionHandler(.performDefaultHandling, nil)
  }

  func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
    lock.lock()
    bytesGot += data.count
    lock.unlock()
  }

  func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
    lock.lock()
    dlErr = error
    let sem = dlSem
    dlSem = nil
    lock.unlock()
    sem?.signal()
  }
}

private func peakRssMiB() -> Double {
  var ru = rusage()
  if getrusage(RUSAGE_SELF, &ru) == 0 {
    return Double(ru.ru_maxrss) / (1024.0 * 1024.0)
  }
  return 0
}

@_cdecl("bench_run_direct_urlsession")
public func benchRunDirectURLSession(_ port: UInt16, _ caPathPtr: UnsafePointer<UInt8>, _ caPathLen: Int, _ uploadFilePtr: UnsafePointer<UInt8>, _ uploadFileLen: Int) {
  let caPath = String(decoding: UnsafeBufferPointer(start: caPathPtr, count: caPathLen), as: UTF8.self)
  let uploadPath = String(decoding: UnsafeBufferPointer(start: uploadFilePtr, count: uploadFileLen), as: UTF8.self)
  let del = DirectBenchDelegate(caPath: caPath)
  let cfg = URLSessionConfiguration.ephemeral
  cfg.httpCookieStorage = nil
  cfg.urlCache = nil
  cfg.urlCredentialStorage = nil
  cfg.httpMaximumConnectionsPerHost = 1000
  cfg.timeoutIntervalForRequest = 3600
  cfg.timeoutIntervalForResource = 3600
  let q = OperationQueue()
  q.maxConcurrentOperationCount = 1
  let session = URLSession(configuration: cfg, delegate: del, delegateQueue: q)

  let url1b = URL(string: "https://127.0.0.1:\(port)/1b")!
  // Warmup
  let wsem = DispatchSemaphore(value: 0)
  session.dataTask(with: url1b) { _, _, _ in wsem.signal() }.resume()
  wsem.wait()

  // Single request latency (median of 30)
  var lats: [Double] = []
  for _ in 0..<30 {
    let t0 = DispatchTime.now().uptimeNanoseconds
    let sem = DispatchSemaphore(value: 0)
    session.dataTask(with: url1b) { _, _, _ in sem.signal() }.resume()
    sem.wait()
    let dt = Double(DispatchTime.now().uptimeNanoseconds - t0) / 1_000_000.0
    lats.append(dt)
  }
  lats.sort()
  print(String(format: "[BENCH] direct_urlsession 1req_med=%.3fms rss=%.1fMiB", lats[lats.count / 2], peakRssMiB()))

  // 200 concurrent 1B HTTPS H2 requests
  let t200 = DispatchTime.now().uptimeNanoseconds
  let grp = DispatchGroup()
  for _ in 0..<200 {
    grp.enter()
    session.dataTask(with: url1b) { _, _, _ in grp.leave() }.resume()
  }
  grp.wait()
  let ms200 = Double(DispatchTime.now().uptimeNanoseconds - t200) / 1_000_000.0
  print(String(format: "[BENCH] direct_urlsession 200x1B=%.1fms rss=%.1fMiB", ms200, peakRssMiB()))

  // 1 GB HTTPS streaming download
  let dlDel = DirectBenchDelegate(caPath: caPath)
  let dlSess = URLSession(configuration: cfg, delegate: dlDel, delegateQueue: q)
  let tDl = DispatchTime.now().uptimeNanoseconds
  let dsem = DispatchSemaphore(value: 0)
  dlDel.dlSem = dsem
  dlSess.dataTask(with: URL(string: "https://127.0.0.1:\(port)/1gb")!).resume()
  dsem.wait()
  let dlSec = Double(DispatchTime.now().uptimeNanoseconds - tDl) / 1_000_000_000.0
  print(String(format: "[BENCH] direct_urlsession dl_1gb=%.3fs (%.1f MiB/s) bytes=%d rss=%.1fMiB", dlSec, 1024.0 / max(dlSec, 1e-6), dlDel.bytesGot, peakRssMiB()))
  dlSess.invalidateAndCancel()

  // 1 GB HTTPS upload from file
  var ureq = URLRequest(url: URL(string: "https://127.0.0.1:\(port)/upload")!)
  ureq.httpMethod = "PUT"
  let tUl = DispatchTime.now().uptimeNanoseconds
  let usem = DispatchSemaphore(value: 0)
  var ulResp = ""
  session.uploadTask(with: ureq, fromFile: URL(fileURLWithPath: uploadPath)) { data, _, _ in
    if let data { ulResp = String(decoding: data, as: UTF8.self) }
    usem.signal()
  }.resume()
  usem.wait()
  let ulSec = Double(DispatchTime.now().uptimeNanoseconds - tUl) / 1_000_000_000.0
  print(String(format: "[BENCH] direct_urlsession ul_1gb_file=%.3fs (%.1f MiB/s) resp=%@ rss=%.1fMiB", ulSec, 1024.0 / max(ulSec, 1e-6), ulResp, peakRssMiB()))

  // 10,000 small WSS messages each way
  let wsURL = URL(string: "wss://127.0.0.1:\(port)/ws")!
  let ws = session.webSocketTask(with: wsURL)
  ws.resume()
  let tWs = DispatchTime.now().uptimeNanoseconds
  let wsSem = DispatchSemaphore(value: 0)
  var received = 0
  func recvNext() {
    ws.receive { res in
      if case .success = res {
        received += 1
        if received >= 10_000 {
          wsSem.signal()
        } else {
          recvNext()
        }
      } else {
        wsSem.signal()
      }
    }
  }
  recvNext()
  for i in 0..<10_000 {
    ws.send(.string("m\(i)")) { _ in }
  }
  wsSem.wait()
  let wsSec = Double(DispatchTime.now().uptimeNanoseconds - tWs) / 1_000_000_000.0
  ws.cancel(with: .normalClosure, reason: nil)
  print(String(format: "[BENCH] direct_urlsession ws_10k=%.3fs (%.0f rt/s) got=%d rss=%.1fMiB", wsSec, Double(received) / max(wsSec, 1e-6), received, peakRssMiB()))

  // 100 open WSS sockets
  let t100 = DispatchTime.now().uptimeNanoseconds
  let g100 = DispatchGroup()
  var tasks: [URLSessionWebSocketTask] = []
  for i in 0..<100 {
    let t = session.webSocketTask(with: wsURL)
    tasks.append(t)
    t.resume()
    g100.enter()
    t.send(.string("s\(i)")) { _ in
      t.receive { _ in g100.leave() }
    }
  }
  g100.wait()
  let ms100 = Double(DispatchTime.now().uptimeNanoseconds - t100) / 1_000_000.0
  let rss100 = peakRssMiB()
  for t in tasks { t.cancel(with: .normalClosure, reason: nil) }
  print(String(format: "[BENCH] direct_urlsession ws_100_open_echo=%.1fms rss=%.1fMiB", ms100, rss100))

  session.invalidateAndCancel()
}
"#;

fn peak_rss_mib() -> f64 {
    unsafe {
        let mut ru: libc::rusage = std::mem::zeroed();
        if libc::getrusage(libc::RUSAGE_SELF, &mut ru) == 0 {
            ru.ru_maxrss as f64 / (1024.0 * 1024.0)
        } else {
            0.0
        }
    }
}

#[test]
#[ignore = "macOS release HTTPS+H2+WSS benchmark; run with --release -- --ignored --nocapture"]
fn bench_macos_exact_vs_direct_urlsession() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let tls_dir = manifest.join("../host/linux/tests/fixtures/tls");
    let ca_der = tls_dir.join("local-ca.der");
    let ca_str = ca_der.to_str().unwrap();
    // SAFETY: benchmark runs single-threaded before URLSession instances start.
    unsafe {
        std::env::set_var("EXACT_BENCH_CA_DER", ca_str);
    }

    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let header = dir.join("bridge.h");
    let bridge = dir.join("bridge.swift");
    std::fs::write(&header, SWIFT_BENCH_HEADER).unwrap();
    std::fs::write(&bridge, SWIFT_BENCH_BRIDGE).unwrap();

    // Create 1 GiB file for file upload benchmark.
    let ul_file = dir.join("upload_1gb.bin");
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&ul_file).unwrap();
        let blk = vec![b'U'; 1024 * 1024];
        for _ in 0..1024 {
            f.write_all(&blk).unwrap();
        }
    }

    let dylib = dir.join("bench_apple.dylib");
    let cache = manifest.join("../target/swift-cache");
    let out = Command::new("xcrun")
        .args([
            "swiftc",
            "-O",
            "-D",
            "EXACT_BENCH_CA",
            "-emit-library",
            "-parse-as-library",
            "-module-name",
            "AppleSocketsBench",
            "-import-objc-header",
            header.to_str().unwrap(),
            "-module-cache-path",
            cache.to_str().unwrap(),
            "-o",
            dylib.to_str().unwrap(),
            manifest
                .join("native-views/LibraryHttp.swift")
                .to_str()
                .unwrap(),
            manifest
                .join("native-views/LibraryHttpTransfers.swift")
                .to_str()
                .unwrap(),
            manifest
                .join("native-views/LibrarySockets.swift")
                .to_str()
                .unwrap(),
            bridge.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "swiftc failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let cpath = CString::new(dylib.to_str().unwrap()).unwrap();
    let handle = unsafe { libc::dlopen(cpath.as_ptr(), libc::RTLD_NOW) };
    assert!(!handle.is_null(), "dlopen failed");
    let sym = |name: &str| {
        let c = CString::new(name).unwrap();
        let p = unsafe { libc::dlsym(handle, c.as_ptr()) };
        assert!(!p.is_null(), "missing {name}");
        p
    };

    let http_hooks = ExactLibraryHttpHooks {
        open: unsafe { std::mem::transmute(sym("bench_http_open")) },
        start: unsafe { std::mem::transmute(sym("bench_http_start")) },
        read_next: unsafe { std::mem::transmute(sym("bench_http_read_next")) },
        push_body: unsafe { std::mem::transmute(sym("bench_http_push_body")) },
        cancel: unsafe { std::mem::transmute(sym("bench_http_cancel")) },
        close: unsafe { std::mem::transmute(sym("bench_http_close")) },
    };
    let ws_hooks = ExactLibrarySocketsHooks {
        open: unsafe { std::mem::transmute(sym("bench_ws_open")) },
        connect: unsafe { std::mem::transmute(sym("bench_ws_connect")) },
        send: unsafe { std::mem::transmute(sym("bench_ws_send")) },
        read: unsafe { std::mem::transmute(sym("bench_ws_read_next")) },
        close_socket: unsafe { std::mem::transmute(sym("bench_ws_close_socket")) },
        drop_socket: unsafe { std::mem::transmute(sym("bench_ws_drop_socket")) },
        close_pool: unsafe { std::mem::transmute(sym("bench_ws_close_pool")) },
    };
    type RunDirectFn = unsafe extern "C" fn(u16, *const u8, usize, *const u8, usize);
    let run_direct: RunDirectFn =
        unsafe { std::mem::transmute(sym("bench_run_direct_urlsession")) };

    let srv = NodeServer::start(NODE_SERVER_JS);
    let port = srv.port;
    println!(
        "[BENCH] macOS HTTPS/H2+WSS server on port {port} baseline_rss={:.1}MiB",
        peak_rss_mib()
    );

    // 1. Direct URLSession baseline.
    let ul_str = ul_file.to_str().unwrap();
    unsafe {
        run_direct(
            port,
            ca_str.as_ptr(),
            ca_str.len(),
            ul_str.as_ptr(),
            ul_str.len(),
        );
    }

    // 2. Exact ApplePooledClient + AppleSocketsClient.
    let http_client = open_client_from_hooks(http_hooks).unwrap();
    let origin = Origin::new("https", "127.0.0.1", port);

    let run_1b = |id: u64| {
        let (tx, rx) = mpsc::channel();
        let c = http_client.clone();
        http_client.start(
            id,
            HopRequest {
                url: format!("https://127.0.0.1:{port}/1b"),
                origin: origin.clone(),
                method: HttpMethod::Get,
                headers: Vec::new(),
                body: HopBody::Empty,
                dest: HopDest::Stream,
                timeout: HopTimeout::Idle,
                writes: false,
                report_progress: false,
                tag: 0,
            },
            Arc::new(move |ev| match ev {
                HopEvent::Chunk { done, .. } => {
                    if done {
                        let _ = tx.send(Ok(()));
                    } else {
                        c.read_next(id);
                    }
                }
                HopEvent::Failed(e) => {
                    let _ = tx.send(Err(e.message));
                }
                _ => {}
            }),
        );
        rx.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
    };
    run_1b(1);
    let mut lats = Vec::with_capacity(30);
    for i in 0..30u64 {
        let t0 = Instant::now();
        run_1b(10 + i);
        lats.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    lats.sort_by(f64::total_cmp);
    println!(
        "[BENCH] exact_apple 1req_med={:.3}ms rss={:.1}MiB",
        lats[lats.len() / 2],
        peak_rss_mib()
    );

    // 200 concurrent 1B HTTPS H2 requests.
    let t0 = Instant::now();
    let rem = Arc::new(AtomicUsize::new(200));
    let (dtx, drx) = mpsc::channel();
    for i in 0..200u64 {
        let id = 100 + i;
        let c = http_client.clone();
        let r = rem.clone();
        let tx = dtx.clone();
        http_client.start(
            id,
            HopRequest {
                url: format!("https://127.0.0.1:{port}/1b"),
                origin: origin.clone(),
                method: HttpMethod::Get,
                headers: Vec::new(),
                body: HopBody::Empty,
                dest: HopDest::Stream,
                timeout: HopTimeout::Idle,
                writes: false,
                report_progress: false,
                tag: 0,
            },
            Arc::new(move |ev| match ev {
                HopEvent::Chunk { done, .. } => {
                    if done {
                        if r.fetch_sub(1, Ordering::AcqRel) == 1 {
                            let _ = tx.send(Ok(()));
                        }
                    } else {
                        c.read_next(id);
                    }
                }
                HopEvent::Failed(e) => {
                    let _ = tx.send(Err(e.message));
                }
                _ => {}
            }),
        );
    }
    drx.recv_timeout(Duration::from_secs(30)).unwrap().unwrap();
    println!(
        "[BENCH] exact_apple 200x1B={:.1}ms rss={:.1}MiB",
        t0.elapsed().as_secs_f64() * 1000.0,
        peak_rss_mib()
    );

    // 1 GB HTTPS streaming download.
    let t0 = Instant::now();
    let got = Arc::new(AtomicUsize::new(0));
    let (tx, rx) = mpsc::channel();
    let c = http_client.clone();
    let g = got.clone();
    http_client.start(
        500,
        HopRequest {
            url: format!("https://127.0.0.1:{port}/1gb"),
            origin: origin.clone(),
            method: HttpMethod::Get,
            headers: Vec::new(),
            body: HopBody::Empty,
            dest: HopDest::Stream,
            timeout: HopTimeout::None,
            writes: false,
            report_progress: false,
            tag: 0,
        },
        Arc::new(move |ev| match ev {
            HopEvent::Chunk { bytes, done } => {
                g.fetch_add(bytes.len(), Ordering::Relaxed);
                if done {
                    let _ = tx.send(Ok(()));
                } else {
                    c.read_next(500);
                }
            }
            HopEvent::Failed(e) => {
                let _ = tx.send(Err(e.message));
            }
            _ => {}
        }),
    );
    rx.recv_timeout(Duration::from_secs(120)).unwrap().unwrap();
    assert_eq!(got.load(Ordering::Relaxed), ONE_GIB);
    let secs = t0.elapsed().as_secs_f64();
    println!(
        "[BENCH] exact_apple dl_1gb={:.3}s ({:.1} MiB/s) rss={:.1}MiB",
        secs,
        1024.0 / secs.max(1e-6),
        peak_rss_mib()
    );

    // 1 GB HTTPS upload from file (`body_file`).
    let t0 = Instant::now();
    let (tx, rx) = mpsc::channel();
    let c = http_client.clone();
    let body_out = Arc::new(Mutex::new(Vec::<u8>::new()));
    let bout = body_out.clone();
    http_client.start(
        501,
        HopRequest {
            url: format!("https://127.0.0.1:{port}/upload"),
            origin: origin.clone(),
            method: HttpMethod::Put,
            headers: Vec::new(),
            body: HopBody::File {
                path: ul_str.to_owned(),
                start: 0,
                length: None,
            },
            dest: HopDest::Stream,
            timeout: HopTimeout::None,
            writes: true,
            report_progress: false,
            tag: 0,
        },
        Arc::new(move |ev| match ev {
            HopEvent::Chunk { bytes, done } => {
                if !bytes.is_empty() {
                    bout.lock().unwrap().extend_from_slice(&bytes);
                }
                if done {
                    let _ = tx.send(Ok(()));
                } else {
                    c.read_next(501);
                }
            }
            HopEvent::Failed(e) => {
                let _ = tx.send(Err(e.message));
            }
            _ => {}
        }),
    );
    rx.recv_timeout(Duration::from_secs(120)).unwrap().unwrap();
    assert_eq!(
        String::from_utf8(body_out.lock().unwrap().clone()).unwrap(),
        format!("{ONE_GIB}")
    );
    let secs = t0.elapsed().as_secs_f64();
    println!(
        "[BENCH] exact_apple ul_1gb_file={:.3}s ({:.1} MiB/s) rss={:.1}MiB",
        secs,
        1024.0 / secs.max(1e-6),
        peak_rss_mib()
    );

    // 1 GB HTTPS upload streamed (`body_channel_len`).
    let t0 = Instant::now();
    let (tx, rx) = mpsc::channel();
    let c = http_client.clone();
    let sent = Arc::new(AtomicUsize::new(0));
    let body_out2 = Arc::new(Mutex::new(Vec::<u8>::new()));
    let bout2 = body_out2.clone();
    let block = vec![b'U'; CHUNK_BYTES];
    http_client.start(
        502,
        HopRequest {
            url: format!("https://127.0.0.1:{port}/upload"),
            origin: origin.clone(),
            method: HttpMethod::Put,
            headers: Vec::new(),
            body: HopBody::Stream {
                length: Some(ONE_GIB as u64),
            },
            dest: HopDest::Stream,
            timeout: HopTimeout::None,
            writes: true,
            report_progress: false,
            tag: 0,
        },
        Arc::new(move |ev| match ev {
            HopEvent::BodyWant { .. } => {
                let cur = sent.load(Ordering::Relaxed);
                if cur < ONE_GIB {
                    let take = (ONE_GIB - cur).min(block.len());
                    sent.store(cur + take, Ordering::Relaxed);
                    c.push_body(502, block[..take].to_vec(), cur + take >= ONE_GIB);
                } else {
                    c.push_body(502, Vec::new(), true);
                }
            }
            HopEvent::Chunk { bytes, done } => {
                if !bytes.is_empty() {
                    bout2.lock().unwrap().extend_from_slice(&bytes);
                }
                if done {
                    let _ = tx.send(Ok(()));
                } else {
                    c.read_next(502);
                }
            }
            HopEvent::Failed(e) => {
                let _ = tx.send(Err(e.message));
            }
            _ => {}
        }),
    );
    rx.recv_timeout(Duration::from_secs(120)).unwrap().unwrap();
    assert_eq!(
        String::from_utf8(body_out2.lock().unwrap().clone()).unwrap(),
        format!("{ONE_GIB}")
    );
    let secs = t0.elapsed().as_secs_f64();
    println!(
        "[BENCH] exact_apple ul_1gb_stream={:.3}s ({:.1} MiB/s) rss={:.1}MiB",
        secs,
        1024.0 / secs.max(1e-6),
        peak_rss_mib()
    );

    // 10,000 small WSS messages each way via Exact LibrarySocketsPool.
    let ws_client = open_ws_client(ws_hooks).unwrap();
    let ws_url = format!("wss://127.0.0.1:{port}/ws");
    let (otx, orx) = mpsc::channel();
    let (dtx, drx) = mpsc::channel();
    let got_ws = Arc::new(AtomicUsize::new(0));
    let wc = ws_client.clone();
    let gw = got_ws.clone();
    ws_client.connect(
        1,
        SocketOpenRequest {
            url: ws_url.clone(),
            origin: Origin::new("wss", "127.0.0.1", port),
            headers: Vec::new(),
            protocols: Vec::new(),
        },
        Arc::new(move |ev| match ev {
            WsEvent::Opened(_) => {
                let _ = otx.send(Ok(()));
            }
            WsEvent::Message(_) => {
                let n = gw.fetch_add(1, Ordering::AcqRel) + 1;
                if n >= WS_COUNT {
                    let _ = dtx.send(Ok(()));
                } else {
                    wc.read(1, 1);
                }
            }
            WsEvent::Failed(e) => {
                let _ = otx.send(Err(e.clone()));
                let _ = dtx.send(Err(e));
            }
            _ => {}
        }),
    );
    orx.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
    ws_client.read(1, 64);
    let t0 = Instant::now();
    for i in 0..WS_COUNT {
        ws_client.send(
            1,
            (i + 1) as u64,
            WsFrame {
                kind: WsMessageKind::Text,
                payload: format!("m{i}").into_bytes(),
            },
        );
    }
    drx.recv_timeout(Duration::from_secs(30)).unwrap().unwrap();
    let secs = t0.elapsed().as_secs_f64();
    ws_client.close(1, 1000, "done".into());
    println!(
        "[BENCH] exact_apple ws_10k={:.3}s ({:.0} rt/s) rss={:.1}MiB",
        secs,
        WS_COUNT as f64 / secs.max(1e-6),
        peak_rss_mib()
    );

    // 100 open WSS sockets.
    let opened = Arc::new(AtomicUsize::new(0));
    let echoed = Arc::new(AtomicUsize::new(0));
    let (aotx, aorx) = mpsc::channel();
    let (aetx, aerx) = mpsc::channel();
    let t0 = Instant::now();
    for i in 0..OPEN_SOCKETS {
        let id = 100 + i as u64;
        let op = opened.clone();
        let ec = echoed.clone();
        let otx = aotx.clone();
        let etx = aetx.clone();
        ws_client.connect(
            id,
            SocketOpenRequest {
                url: ws_url.clone(),
                origin: Origin::new("wss", "127.0.0.1", port),
                headers: Vec::new(),
                protocols: Vec::new(),
            },
            Arc::new(move |ev| match ev {
                WsEvent::Opened(_) => {
                    if op.fetch_add(1, Ordering::AcqRel) + 1 == OPEN_SOCKETS {
                        let _ = otx.send(Ok(()));
                    }
                }
                WsEvent::Message(_) => {
                    if ec.fetch_add(1, Ordering::AcqRel) + 1 == OPEN_SOCKETS {
                        let _ = etx.send(Ok(()));
                    }
                }
                WsEvent::Failed(e) => {
                    let _ = otx.send(Err(e.clone()));
                    let _ = etx.send(Err(e));
                }
                _ => {}
            }),
        );
    }
    aorx.recv_timeout(Duration::from_secs(20)).unwrap().unwrap();
    let open_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let rss_open = peak_rss_mib();
    for i in 0..OPEN_SOCKETS {
        let id = 100 + i as u64;
        ws_client.read(id, 1);
        ws_client.send(
            id,
            1,
            WsFrame {
                kind: WsMessageKind::Text,
                payload: format!("s{i}").into_bytes(),
            },
        );
    }
    aerx.recv_timeout(Duration::from_secs(20)).unwrap().unwrap();
    let total_ms = t0.elapsed().as_secs_f64() * 1000.0;
    for i in 0..OPEN_SOCKETS {
        ws_client.close(100 + i as u64, 1000, "done".into());
    }
    println!(
        "[BENCH] exact_apple ws_100_open connect={:.1}ms total_echo={:.1}ms rss={:.1}MiB",
        open_ms, total_ms, rss_open
    );

    drop(ws_client);
    drop(http_client);

    // 3. Second interleaved direct URLSession pass to rule out thermal/warmup drift.
    unsafe {
        run_direct(
            port,
            ca_str.as_ptr(),
            ca_str.len(),
            ul_str.as_ptr(),
            ul_str.len(),
        );
    }
}
