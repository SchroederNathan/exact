# Drive an Android avatar from camera frames

To let Exact manage the front camera, [install the provider](#check-the-installed-camera).
If your Kotlin module already owns the camera, copy the adapter below and
handle permission, capture, orientation and lifecycle in your app.
Inference runs on the device. The renderer receives one record for each
tracked image on the calling thread. No Contract update is needed.

## Package the tracker

Copy [AvatarVideo.kt](AvatarVideo.kt), [AvatarFrames.kt](AvatarFrames.kt)
and [SDK](SDK) into the Android directory of your module. The example uses
`package exact.local.avatar`. Change it to match your module. Keep the Kotlin
files beside `SDK`. Exact exports the Gradle runtime classpath for the
provider. The Java library in `SDK` supplies the pinned dependency and R8
rules. Its `runtimeOnly` dependency is unavailable to code compiled inside
`SDK`.

If you already have a Gradle project, merge the dependency, include the
[R8 rules](SDK/src/main/resources/META-INF/proguard/face.pro) in its JAR
under `META-INF/proguard/` and [regenerate its pins](../../AUTHORING.md#lock-a-gradle-library).
Warm the cache from the SDK directory with
`gradle assemble dependencies --configuration runtimeClasspath`.

## Bundle the model

Download the [Face Landmarker float16 model, version 1](https://storage.googleapis.com/mediapipe-models/face_landmarker/face_landmarker/float16/1/face_landmarker.task)
as `assets/face.task`. Check its SHA-256 before packaging it.

```text
64184e229b263107bc2b804c6625db1341ff2bb731874b0bcc2fe6544e0bc9ff
```

Merge [AndroidManifest.xml](AndroidManifest.xml) into the app’s
`android/AndroidManifest.xml`. Its rules remove network permissions and
background components contributed by the transport libraries. The Android
host still declares its own network permissions. Review the rules if
another feature uses those libraries.

Merge these entries into `app.json` to bundle the model and approve the
arm64 library.

```json
{
  "host": {"android": {"assets": ["assets/face.task"]}},
  "android": {
    "contributions": {
      "com.google.mediapipe:tasks-vision:0.10.29": [
        "jni/arm64-v8a/libmediapipe_tasks_vision_jni.so"
      ]
    }
  }
}
```

The model takes 3,758,596 bytes and the arm64 native library takes
10,422,848 bytes before compression, plus the JVM classes and dependencies.
Only apps using the tracker need these inputs. MediaPipe publishes
its [source](https://github.com/google-ai-edge/mediapipe/blob/master/LICENSE)
and [models](https://ai.google.dev/edge/mediapipe/solutions/vision/face_landmarker#models)
under Apache 2.0 unless marked otherwise. Include the license and applicable
notices when distributing the app. Review the
[SDK privacy notice](https://ai.google.dev/edge/mediapipe/solutions/privacy)
and explain camera use in your app.

## Feed the renderer

Create one tracker per capture on a worker thread. Keep the same worker for
every call. Here `renderer.update` copies the values into the game input queue.

```kotlin
val video = AvatarVideo(context) { seconds, values ->
    if (values == null) renderer.reset() else renderer.update(seconds, values)
}
try {
    for (frame in cameraFrames) {
        video.accept(frame.bitmap, frame.timestampNs / 1_000_000L)
    }
} finally {
    video.close()
}
```

Pass upright, unmirrored ARGB_8888 bitmaps with increasing millisecond
timestamps. The adapter skips repeated and older timestamps before inference.
Each call consumes and recycles the bitmap. Keep at most the
latest waiting frame if inference falls behind. End the loop on pause or
stop. The callback receives null once on face loss or when closing with a
tracked face. Copy the 64 floats before returning if another thread needs
them. The array is reused.

Slots 0–51 follow the [Swift order](../../schema/src/local/install/face-tracking/Provider.swift).
For example, read left blink at 8 and jaw opening at 24. The model supplies
51 matching weights. The adapter ignores `_neutral` and leaves `tongueOut`
at zero. Slots 52–55 are the camera-relative head quaternion in x, y, z, w
order. Hold the camera steady when comparing with world-space motion.
Apply slots 56–59 to the subject’s left eye joint and 60–63 to the right,
both relative to the head and in x, y, z, w order. Positive x rotation
turns the eyes down. Positive y rotation turns them toward the right of
the unmirrored image (the subject’s left). Let the joints inherit the
head turn once.

These are animation estimates. The adapter measures each
[iris center](https://github.com/google-ai-edge/mediapipe/blob/master/mediapipe/modules/face_landmark/tensors_to_face_landmarks_with_attention.pbtxt)
from the midpoint of the corners horizontally and the midpoint of the
lids vertically, in units of eye width. A shift of one fifth of the width
along one axis gives about 23° of turn. Each axis alone tops out at 33°.
The estimate has no twist or individual calibration. Lid motion, head angle
and camera perspective can shift the result. Don’t use it to select a
screen target. Missing landmarks or a lid gap below 10% of eye width give
identity. If you call `AvatarFrames.accept` directly, pass the upright
width divided by height as a float before the detector lambda. The two-argument
form assumes a square image.

## Check the installed camera

Run `exact module install face-tracking`. The installer supplies the adapter
and SDK. [Bundle the model](#bundle-the-model), add `media.camera` to
`grants` and approve `android.permission.CAMERA` in `android.permissions`.
Use this `app.contract`.

```contract
use { startFaceTracking, stopFaceTracking } from "local/face-tracking"

component App:
  mutation started as shape bool
  action start:
    send started = startFaceTracking()
  action stop:
    stopFaceTracking()
  view:
    column:
      button "Start" press=start
      button "Stop" press=stop
```

For a local test, put this in `receive` in the installed `android/Provider.kt`.

```kotlin
if (values == null) android.util.Log.i("Avatar", "reset")
else {
    check(values.size == 64)
    android.util.Log.i("Avatar", "jaw=${values[24]} headY=${values[53]} " +
        "leftY=${values[57]} rightY=${values[61]}")
}
```

Build the arm64 APK as below. Start an Android emulator with
`-camera-front videofile:/path/to/face.mp4`. Use a clip of one face with
the mouth closed, then open. Orient the clip for the sensor. Install and
launch the app. Deny the first press and check that no camera opens.
Grant access on the next press. In `adb logcat -s Avatar`, check that the
jaw score rises as the mouth opens. If the emulator holds the first frame,
compare two runs with the closed and open expressions as the first frame. Press Stop while the face is visible.
Expect one reset and no active client in `adb shell dumpsys media.camera`.
Repeat with Home in place of Stop. To check direction, look at the lens
while turning the face toward the right of the unmirrored image. Expect
positive head Y and negative eye Y on both sides. Turn the other way and
check that all three signs reverse. Remove the logging before shipping.

## Run a manual check on Android

The module needs its own Kotlin provider. To try one photo before wiring
up the camera, use an app with `"packages": ["local/avatar"]` in
`app.json`. Add an upright photo with a face as `assets/faces.jpg` and
list it next to `assets/face.task` in `host.android.assets`.

Declare the view in `modules/avatar/module.contract`.

```contract
module:
  view avatar-view:
    prop title: string
```

Use this test provider in `modules/avatar/android/Provider.kt`. It checks
that delivery and shutdown hold the same lock and that a late frame is
recycled silently.

```kotlin
package exact.local.avatar

import android.graphics.BitmapFactory
import exact.android.*

private class Avatar(module: ExactModule, events: ExactNativeEvents) : ExactNativeInstance(events) {
    override val view = android.widget.TextView(module.androidContext)
    override fun setProps(props: Map<String, String>) {}

    init {
        val context = module.androidContext
        Thread {
            fun photo() = context.assets.open("app_assets/faces.jpg").use {
                requireNotNull(BitmapFactory.decodeStream(it))
            }
            var samples = 0
            var resets = 0
            lateinit var video: AvatarVideo
            video = AvatarVideo(context) { _, values ->
                check(Thread.holdsLock(video))
                if (values == null) resets++ else {
                    check(values.size == 64)
                    samples++
                }
            }
            video.use { it.accept(photo(), 0) }
            val late = photo()
            video.accept(late, 1)
            check(late.isRecycled && samples == 1 && resets == 1)
            android.util.Log.i("Avatar", "One sample and one reset")
        }.start()
    }
}

private class AvatarModule(context: ExactModuleContext) : ExactModule(context) {
    override val views = mapOf("avatar-view" to ExactNativeFactory { module, _, events ->
        Avatar(module, events)
    })
}

fun exactModule(context: ExactModuleContext): ExactModule = AvatarModule(context)
```

Mount the view in `app.contract`.

```contract
use avatar-view from "local/avatar"

component App:
  view:
    avatar-view title="Test" width=200 height=200
```

Run `exact build android --profile app-drop --abis arm64-v8a --out out`.
Install the APK on an arm64 device and open the app. Look for
`One sample and one reset` in `adb logcat -s Avatar`.

## Check the mapping

From the repository root, set `core` and `vision` to the paths of
`classes.jar` extracted separately from the locked tasks-core and
tasks-vision AARs. Run the manual JVM test against the Swift provider.

```sh
p=modules/examples/face-tracking
kotlinc -cp "$core:$vision" "$p"/AvatarFrames*.kt -d "$TMPDIR/avatar.jar"
kotlin -cp "$core:$vision:$TMPDIR/avatar.jar" exact.local.avatar.AvatarFramesTestKt \
  modules/schema/src/local/install/face-tracking/Provider.swift
```
