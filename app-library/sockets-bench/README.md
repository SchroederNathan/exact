# AppCode Release Check (`dev.exact.appcode`, LLP 1279 Step 5b)

Standalone release app for iPhone (unsigned) and Android verifying all 7 networking checks against a build-time test server (`EXACT_PHONE_CHECK_SERVER`, default `http://127.0.0.1:18441`), printing one line per check in the form `PHONE <check> OK|WRONG: <values>`:

1. `reply_parts` — 16 MiB streaming reply with a 2 s slow-reader pause while the server counts bytes sent.
2. `body_parts` — chunked and fixed-length streaming request bodies sent in parts.
3. `file_progress` — direct file download (`save_to_file`) and file upload (`body_file`) with foreground progress callbacks.
4. `bg_transfer` — background download that completes while the app is suspended and is found again on return to the foreground (or relaunch).
5. `ws_50_close` — WebSocket receiving 50 messages and an RFC 6455 close `(1000, "all-50")` under a 20 ms slow reader.
6. `ws_refused` — refused WebSocket handshakes distinguishing `401` (`WWW-Authenticate`) from `503` (`Retry-After`) with `ErrorKind::HttpStatus`.
7. `tcp_udp` — raw TCP and UDP echo over `std::net` via `exact_app::blocking`.

## Start the Mac test server

```sh
node target/phone-check/server.mjs
```

## Build

```sh
# Unsigned iPhone arm64 release (.app)
EXACT_PHONE_CHECK_SERVER=http://<mac-ip>:18441 \
  cargo run --offline -p exact-apple-tool -- build device core --app app-library/sockets-bench/app.contract

# Android release APK
(cd app-library/sockets-bench && \
  EXACT_PHONE_CHECK_SERVER=http://<mac-ip>:18441 exact build android --release)
```
