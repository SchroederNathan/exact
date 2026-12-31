# Android socket tests

Run the compiled app code and declared stream tests from the repository root with JDK 17 or newer, Kotlin and the Android SDK installed.

```sh
cargo test -p exact-android --test jvm_regressions -- --ignored --nocapture --exact \
  library_http::library_http_repair_tests_verify_step5b_repairs \
  event_streams::a_stream_reaches_the_engine_in_order_and_each_seed_is_refused
```

The compiled app test opens ten WebSockets at a time on loopback. Each wave waits for all ten upgrades and open events. After 30 waves, a further socket has to work while all 300 remain open. Each end checks the socket ID in the text and the close reason. A burst of 301 connects can overflow the operating system's listen queue before the test server accepts them, even when it asks for a larger backlog.

The HTTP test cancels each of 20 redirects from its response callback and waits for the final chunk of each replacement request. The declared stream test stalls a peer after it receives the upgrade request or the start of the TLS handshake. This keeps TLS initialization time out of the wait for the idle event.

## Repeat the two compiled app checks on an emulator

Set `ANDROID_SERIAL` to the serial of a disposable emulator. Set `ANDROID_HOME` to the SDK with platform 36 and build tools 36.0.0, and `KOTLINC` to the Kotlin compiler in its distribution. Run these commands in Bash from the repository root.

```bash
set -e
host=android/hybrid/app/src/main/java/exact/android/appcode
stdlib="$(dirname "$KOTLINC")/../lib/kotlin-stdlib.jar"
platform="$ANDROID_HOME/platforms/android-36/android.jar"
out=$(mktemp -d)
"$KOTLINC" -J-Xmx1G -jvm-target 17 -no-stdlib -no-reflect -cp "$stdlib:$platform" \
  "$host"/Library{Http,HttpUrlPool,HttpEngine,TransferService,Sockets,SocketsCodec}.kt \
  android/hybrid/tests/jvm/LibraryHttp{Test,RepairTest}.kt -d "$out/tests.jar"
"$ANDROID_HOME/build-tools/36.0.0/d8" --min-api 29 --lib "$platform" \
  --output "$out/sockets.jar" "$out/tests.jar" "$stdlib"
adb="$ANDROID_HOME/platform-tools/adb"
jar=/data/local/tmp/exact-sockets.jar
"$adb" -s "$ANDROID_SERIAL" push "$out/sockets.jar" "$jar"
"$adb" -s "$ANDROID_SERIAL" shell "chmod 444 $jar && dalvikvm -cp $jar \
  exact.android.LibraryHttpRepairTest item22_300_open_ws_sockets_plus_one \
  audit_http_worker_interrupt_not_poisoned"
```

A successful run reports 301 WebSockets opened, echoed and closed on both ends, followed by a pass for each check. The same two check names work after `java -cp "$out/tests.jar:$stdlib:$platform" exact.android.LibraryHttpRepairTest` on the JVM.
